#if SELF_TEST
  import AppKit
  import Combine

  // Send events directly to our window. No desktop capture, accessibility
  // permissions, global input events or clipboard writes are needed.
  final class ToolbarTest: NSObject, NSApplicationDelegate {
    var window: NSWindow!

    func applicationDidFinishLaunching(_ note: Notification) {
      window = CapturePanel.make()
      recorder.exampleDisplay = "Main display   ·   1920 × 1080"
      window.makeKeyAndOrderFront(nil)
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.16) { self.runChecks() }
    }

    private func settle() {
      RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.14))
    }

    private func verify(_ pass: Bool, _ info: String) {
      guard pass else {
        print("FAILED", info, window.frame)
        exit(1)
      }
      print("ok", info)
    }

    private func click(_ x: CGFloat, _ y: CGFloat = 32) {
      for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = NSEvent.mouseEvent(
          with: type, location: NSPoint(x: x, y: y), modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!
        window.sendEvent(event)
      }
      settle()
    }

    private func runChecks() {
      let start = window.frame
      verify(window.isVisible && start.width == 644 && start.height == 64, "toolbar size")
      var toolbarUpdates = 0
      var meterUpdates = 0
      let panelObservation = recorder.objectWillChange.sink { toolbarUpdates += 1 }
      let meterObservation = recorder.meter.objectWillChange.sink { meterUpdates += 1 }
      recorder.meter.update(clock: "00:03", written: "1.2 MB")
      recorder.meter.update(clock: "00:03", written: "1.2 MB")
      verify(toolbarUpdates == 0 && meterUpdates == 1, "timer only refreshes a changed capsule")
      panelObservation.cancel()
      meterObservation.cancel()
      verify(Recorder.outputSize(CGSize(width: 3840, height: 2160), limit: 1920)
             == CGSize(width: 1920, height: 1080), "Retina output cap")
      verify(Recorder.outputSize(CGSize(width: 413, height: 511), limit: 1280)
             == CGSize(width: 412, height: 510), "small output stays even without upscaling")
      click(358)
      verify(recorder.audio && !recorder.mic, "system audio")
      click(396)
      verify(recorder.audio && recorder.mic, "microphone")
      click(358)
      click(396)
      verify(!recorder.audio && !recorder.mic, "audio off")

      recorder.area = NSRect(x: 0, y: 0, width: 440, height: 200)
      click(158)
      verify(recorder.mode == 2 && recorder.shortSource == "440 × 200", "region")
      let source = recorder.screenID
      let prior = recorder.area
      recorder.commitArea(nil, on: 0)
      verify(recorder.area == prior && recorder.screenID == source, "Escape preserves region")
      if let screen = recorder.screen {
        let w = Int(440 * screen.backingScaleFactor)
        let h = Int(200 * screen.backingScaleFactor)
        verify(recorder.plannedOutput == "\(w) × \(h) px", "region output in pixels")
      }
      click(78)
      verify(recorder.mode == 0, "display")
      recorder.last = recorder.dir.appendingPathComponent("demo.mp4")
      recorder.copied = true
      settle()
      verify(window.frame.origin == start.origin && window.frame.height == 122, "clip anchored")
      click(609, 93)
      verify(recorder.last == nil && window.frame == start, "dismiss clip")
      recorder.last = recorder.dir.appendingPathComponent(UUID().uuidString + ".mp4")
      recorder.copied = true
      recorder.copyLast()
      verify(recorder.message != nil && recorder.last == nil && !recorder.copied,
             "missing clip clears stale result without copying")
      recorder.message = "Allow screen recording, then reopen RustReel."
      recorder.permissions = true
      settle()
      verify(window.frame.origin == start.origin && window.frame.height == 122, "error anchored")
      click(609, 93)
      verify(recorder.message == nil && window.frame == start, "dismiss error")

      click(470)
      settle()
      verify(
        NSApp.windows.contains { $0 !== window && $0.isVisible && $0.frame.width > 250 },
        "options popover")
      click(470)
      settle()
      click(25)
      verify(!window.isVisible, "close")
      window.makeKeyAndOrderFront(nil)
      settle()
      verify(window.isVisible && window.frame.size == start.size, "reopen")
      let escape = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, characters: "\u{1b}",
        charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: 53)!
      window.sendEvent(escape)
      settle()
      verify(!window.isVisible, "escape")
      exit(0)
    }
  }
#endif
