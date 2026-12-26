import AppKit
import Carbon.HIToolbox
import SwiftUI

let bundleRoot = Bundle.main.bundleURL.deletingLastPathComponent()
#if SELF_TEST
  let recorder = Recorder(
    root: URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(
      ".local/smoke"))
#else
  let recorder = Recorder(root: bundleRoot.appendingPathComponent("Recordings", isDirectory: true))
#endif
let app = NSApplication.shared

func hotKeyHandler(
  _ next: EventHandlerCallRef?, _ event: EventRef?, _ info: UnsafeMutableRawPointer?
) -> OSStatus {
  guard let event else { return OSStatus(eventNotHandledErr) }
  var id = EventHotKeyID()
  guard
    GetEventParameter(
      event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil,
      MemoryLayout<EventHotKeyID>.size, nil, &id) == noErr, id.signature == 0x5252_454c, id.id == 1
  else { return OSStatus(eventNotHandledErr) }
  recorder.key(GetEventKind(event) == UInt32(kEventHotKeyPressed))
  return noErr
}
final class CapturePanel: NSWindow {
  override var canBecomeKey: Bool { true }
  override var canBecomeMain: Bool { true }

  static func make() -> CapturePanel {
    let size = NSSize(width: PanelSize.width, height: PanelSize.height)
    let visible = NSScreen.main?.visibleFrame ?? NSRect(origin: .zero, size: size)
    let point = NSPoint(x: round(visible.midX - size.width / 2), y: visible.minY + 36)
    let window = CapturePanel(
      contentRect: NSRect(origin: point, size: size),
      styleMask: [.borderless], backing: .buffered, defer: false)
    window.title = "RustReel"
    window.isMovableByWindowBackground = true
    window.isRestorable = false
    window.isReleasedWhenClosed = false
    window.level = .floating
    window.isOpaque = false
    window.backgroundColor = .clear
    window.hasShadow = true
    window.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
    let panel = NSHostingView(rootView: Dashboard(model: recorder))
    panel.sizingOptions = []
    window.contentView = panel
    recorder.window = window
    return window
  }
}
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
  var window: NSWindow!
  func applicationDidFinishLaunching(_ notification: Notification) {
    recorder.loadOptions()
    let bar = NSMenu()
    let root = bar.addItem(withTitle: "RustReel", action: nil, keyEquivalent: "")
    let menus = NSMenu(title: "RustReel")
    menus.addItem(
      withTitle: "Hide RustReel", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
    menus.addItem(
      withTitle: "Close window", action: #selector(closePanel), keyEquivalent: "w").target = self
    menus.addItem(.separator())
    menus.addItem(
      withTitle: "Quit RustReel", action: #selector(NSApplication.terminate(_:)),
      keyEquivalent: "q")
    root.submenu = menus
    app.mainMenu = bar
    window = CapturePanel.make()
    window.delegate = self
    let status = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    recorder.status = status
    status.button?.image = NSImage(
      systemSymbolName: "record.circle", accessibilityDescription: "RustReel")
    status.button?.imagePosition = .imageLeading
    status.button?.action = #selector(click)
    status.button?.target = self
    status.button?.toolTip = "RustReel"
    let hotID = EventHotKeyID(signature: 0x5252_454c, id: 1)
    var events = [
      EventTypeSpec(
        eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed)),
      EventTypeSpec(
        eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyReleased)),
    ]
    let handler = InstallEventHandler(
      GetApplicationEventTarget(), hotKeyHandler, 2, &events, nil, nil)
    let result = RegisterEventHotKey(
      UInt32(kVK_ANSI_R), UInt32(controlKey | shiftKey), hotID, GetApplicationEventTarget(), 0,
      &recorder.keyRef)
    if result != noErr || handler != noErr {
      recorder.hotkey = false
      recorder.message = "⌃⇧R is unavailable. Use the Record button."
    }
    recorder.fitPanel(detail: recorder.message != nil)
    recorder.show()
  }
  @objc func closePanel() { window.close() }
  @objc func click() {
    if recorder.phase == 2 {
      recorder.stop()
    } else if recorder.phase == 0 && !recorder.busy {
      recorder.show()
    }
  }
  func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool
  {
    if recorder.overlay == nil { recorder.show() }
    return true
  }
  func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
    if recorder.phase == 0 { return .terminateNow }
    recorder.quitAfter = true
    if recorder.phase == 2 { recorder.stop() }
    return .terminateLater
  }
  func applicationWillTerminate(_ notification: Notification) {
    recorder.saveOptions()
    if let key = recorder.keyRef { UnregisterEventHotKey(key) }
    if let s = recorder.status { NSStatusBar.system.removeStatusItem(s) }
  }
}

#if SELF_TEST
  if CommandLine.arguments.last == "--compress-test" {
    let big = ProcessInfo.processInfo.environment["RR_BIG"] == "1"
    let source = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
      .appendingPathComponent(big ? ".local/tests/large.mp4" : ".local/tests/ruch.mp4")
    Task { @MainActor in
      do {
        let url = try await ShareCopy.sized(source, bytes: big ? 5_000_000 : 440000)
        print("Compressed", url.path)
        exit(0)
      } catch {
        print("ERROR", error)
        exit(1)
      }
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 20) {
      print("Export timeout")
      exit(2)
    }
    app.run()
  }
  if CommandLine.arguments.last == "--toolbar-test" {
    let inspector = ToolbarTest()
    app.setActivationPolicy(.accessory)
    app.delegate = inspector
    DispatchQueue.main.asyncAfter(deadline: .now() + 10) {
      print("Toolbar test timed out")
      exit(2)
    }
    app.run()
  }
  let tester = Smoke()
  app.delegate = tester
  app.setActivationPolicy(.accessory)
  app.run()
#else
  if CommandLine.arguments.count == 3 && CommandLine.arguments[1] == "--render" {
    let dir = URL(fileURLWithPath: CommandLine.arguments[2])
    app.appearance = NSAppearance(named: .aqua)
    func draw<V: View>(_ view: V, _ width: Int, _ height: Int, _ name: String) throws {
      let v = NSHostingView(rootView: view)
      let frame = NSRect(x: 0, y: 0, width: width, height: height)
      let w = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
      w.isOpaque = false
      w.backgroundColor = .clear
      w.appearance = app.appearance
      w.contentView = v
      v.frame = frame
      v.layoutSubtreeIfNeeded()
      v.displayIfNeeded()
      let bitmap = v.bitmapImageRepForCachingDisplay(in: frame)!
      v.cacheDisplay(in: frame, to: bitmap)
      let png = bitmap.representation(using: .png, properties: [:])!
      try png.write(to: dir.appendingPathComponent(name + ".png"))
    }
    recorder.exampleDisplay = "Main display   ·   1920 × 1080"
    recorder.clock = "00:14"
    recorder.written = "2.4 MB"
    try draw(RecordingCapsule(model: recorder), 205, 46, "capsule")
    try draw(ProjectBanner(), 640, 210, "banner")
    try draw(Reel(), 256, 256, "logo")
    try draw(BrandIcon(), 1024, 1024, "icon")
    let width = Int(PanelSize.width)
    let height = Int(PanelSize.height)
    let expanded = height + Int(PanelSize.detail)
    try draw(Dashboard(model: recorder), width, height, "dashboard")
    let options = RecordingOptions(model: recorder).background(Color(nsColor: .windowBackgroundColor))
    let optionHeight = Int(ceil(NSHostingView(rootView: options).fittingSize.height))
    try draw(options, 298, optionHeight, "options")
    app.appearance = NSAppearance(named: .darkAqua)
    try draw(Dashboard(model: recorder), width, height, "dark")
    recorder.maxMB = 10
    recorder.last = dir.appendingPathComponent("test.mp4")
    recorder.metadata = "00:08  ·  1.4 MB  ·  MP4"
    recorder.copied = true
    recorder.audio = true
    try draw(Dashboard(model: recorder), width, expanded, "done")
    recorder.message = "Allow screen recording, then reopen RustReel."
    recorder.permissions = true
    recorder.exampleDisplay = "A very long source title that cannot fit in a toolbar item"
    try draw(Dashboard(model: recorder), width, expanded, "warning")
    exit(0)
  }
  let delegate = AppDelegate()
  app.delegate = delegate
  app.setActivationPolicy(.regular)
  app.run()

#endif
