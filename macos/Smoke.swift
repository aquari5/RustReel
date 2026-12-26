#if SELF_TEST
  import AppKit
  import SwiftUI
  import ScreenCaptureKit

  final class Pattern: NSView {
    var pos = 0
    override func draw(_ dirtyRect: NSRect) {
      NSColor(calibratedWhite: 0.085, alpha: 1).setFill()
      bounds.fill()
      NSGraphicsContext.current?.cgContext.scaleBy(x: 3, y: 3)
      let title = NSAttributedString(
        string: "RustReel   /   TEST",
        attributes: [
          .foregroundColor: NSColor.white,
          .font: NSFont.monospacedSystemFont(ofSize: 19, weight: .semibold),
        ])
      title.draw(at: NSPoint(x: 34, y: 106))
      NSColor.systemOrange.setFill()
      NSBezierPath(
        roundedRect: NSRect(x: 34, y: 62, width: Double(pos % 100) * 2.52 + 1, height: 9),
        xRadius: 4, yRadius: 4
      ).fill()
    }
  }
  final class Smoke: NSObject, NSApplicationDelegate {
    let pattern = Pattern(frame: CGRect(x: 0, y: 0, width: 960, height: 540))
    var testWindow: NSWindow!
    var triggered = false
    var started: TimeInterval?
    var stopped: TimeInterval?
    var requested: TimeInterval = 0
    func applicationDidFinishLaunching(_ note: Notification) {
      testWindow = NSWindow(
        contentRect: NSRect(x: 30, y: 55, width: 960, height: 540), styleMask: .borderless,
        backing: .buffered, defer: false)
      testWindow.title = "RustReel · TEST"
      testWindow.contentView = pattern
      testWindow.isOpaque = true
      testWindow.backgroundColor = .black
      testWindow.orderFrontRegardless()
      recorder.mode = 1
      recorder.windowID = CGWindowID(testWindow.windowNumber)
      recorder.audio = false
      recorder.mic = false
      recorder.autoCopy = false
      recorder.cursor = false
      recorder.fps = Int(ProcessInfo.processInfo.environment["RR_FPS"] ?? "30") ?? 30
      recorder.hold = recorder.fps == 60
      let start = ProcessInfo.processInfo.systemUptime
      _ = Timer.scheduledTimer(withTimeInterval: 1.0 / 60, repeats: true) { [self] _ in
        let now = ProcessInfo.processInfo.systemUptime
        pattern.pos += 1
        pattern.needsDisplay = true
        if !triggered && now - start > 0.38 {
          triggered = true
          requested = now
          recorder.key(true)
          if !recorder.hold { recorder.key(false) }
        }
        if recorder.phase == 2 && started == nil {
          started = now
          print("start callback ms", Int((now - requested) * 1000))
        }
        if let t = started, now - t >= 2.2 && stopped == nil {
          stopped = now
          recorder.key(!recorder.hold)
        }
        if let msg = recorder.message {
          print("ERROR", msg)
          exit(1)
        }
        if let file = recorder.last, let t = stopped {
          print("finalized ms", Int((now - t) * 1000))
          print("FILE", file.path)
          exit(0)
        }
        if now - start > 15 {
          print("Timed out", recorder.phase)
          exit(2)
        }
      }
    }
  }
#endif
