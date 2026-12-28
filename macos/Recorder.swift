import AVFoundation
import AppKit
import Carbon.HIToolbox
import ScreenCaptureKit

// All mutations and calls across the Rust bridge are serialized on the main queue.
final class Recorder: NSObject, ObservableObject, SCStreamDelegate, SCRecordingOutputDelegate {
  let dir: URL
  let core: RR
  weak var window: NSWindow?
  var overlay: NSWindow?
  var status: NSStatusItem?
  var keyRef: EventHotKeyRef?
  var quitAfter = false

  var timeout: DispatchWorkItem?
  var timer: Timer?
  var stream: SCStream?
  var output: SCRecordingOutput?
  var screenID = CGMainDisplayID()
  var windowID: CGWindowID?
  var ownerPID: pid_t?
  var capsule: NSPanel?
  var canShowCapsule = false
  @Published var showCapsule = true
  let meter = CapsuleMeter()
  private var lastSavedOptions: [String: Int]?
  private lazy var stamp: DateFormatter = {
    let date = DateFormatter()
    date.locale = Locale(identifier: "en_US_POSIX")
    date.timeZone = .autoupdatingCurrent
    date.dateFormat = "yyyy-MM-dd_HH-mm-ss"
    return date
  }()
  var area: CGRect?
  var windowName = ""
  var windowPixels: CGSize?

  var frozenSeconds: UInt64 = 0
  var currentFile: URL?
  var shortcutHeld = false
  var pendingRelease = false
  @Published var hold = false
  @Published var mode = 0
  @Published var fps = 30
  @Published var limit = 1920
  @Published var audio = false
  @Published var mic = false
  @Published var cursor = true
  @Published var hotkey = true
  @Published var autoCopy = true
  @Published var maxMB = 0
  @Published var exporting = false
  @Published var phase: UInt32 = 0
  @Published var busy = false
  @Published var message: String?
  @Published var permissions = false
  @Published var last: URL?
  @Published var copied = false
  @Published var metadata = ""

  init(root: URL) {
    dir = root
    core = rr_new(root.path)
    super.init()
  }
  deinit { rr_free(core) }
  func loadOptions() {
    let file = dir.deletingLastPathComponent().appendingPathComponent("RustReel.json")
    guard
      let attrs = try? file.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey]),
      attrs.isRegularFile == true, attrs.isSymbolicLink == false, (attrs.fileSize ?? Int.max) <= 4096,
      let data = try? Data(contentsOf: file),
      let prefs = try? JSONDecoder().decode([String: Int].self, from: data)
    else { return }
    lastSavedOptions = prefs
    if let n = prefs["fps"], [30, 60].contains(n) { fps = n }
    if let n = prefs["width"], [1280, 1920, 2560, 3840].contains(n) { limit = n }
    if let n = prefs["maxMB"], [0, 5, 10, 25, 50].contains(n) { maxMB = n }
    showCapsule = prefs["capsule"] != 0
    cursor = prefs["cursor"] != 0
    autoCopy = prefs["autoCopy"] != 0
    hold = prefs["hold"] == 1
  }
  func saveOptions() {
    #if !SELF_TEST
      let prefs = [
        "fps": fps, "width": limit, "maxMB": maxMB, "cursor": cursor ? 1 : 0,
        "autoCopy": autoCopy ? 1 : 0, "hold": hold ? 1 : 0, "capsule": showCapsule ? 1 : 0,
      ]
      guard prefs != lastSavedOptions else { return }
      do {
        let data = try JSONEncoder().encode(prefs)
        try data.write(
          to: dir.deletingLastPathComponent().appendingPathComponent("RustReel.json"),
          options: .atomic)
        lastSavedOptions = prefs
      } catch {
        // Recording must still work when only the preferences file is read-only.
        lastSavedOptions = nil
      }
    #endif
  }
  var screen: NSScreen? { NSScreen.screens.first { $0.displayID == screenID } }
  // Match the exact even output dimensions used when the stream starts.
  static func outputSize(_ pixels: CGSize, limit: Int) -> CGSize {
    let packed = rr_size(UInt32(pixels.width), UInt32(pixels.height), UInt32(limit))
    return CGSize(width: Int(packed >> 32), height: Int(packed & 0xffff_ffff))
  }
  var plannedOutput: String? {
    let pixels: CGSize
    if mode == 1 {
      guard windowID != nil, let windowPixels else { return nil }
      pixels = windowPixels
    } else {
      guard let screen, let size = mode == 2 ? area?.size : screen.frame.size else { return nil }
      pixels = CGSize(width: size.width * screen.backingScaleFactor,
                      height: size.height * screen.backingScaleFactor)
    }
    let size = Self.outputSize(pixels, limit: limit)
    return "\(Int(size.width)) × \(Int(size.height)) px"
  }
  var exampleDisplay: String?
  var sourceLabel: String {
    if let exampleDisplay { return exampleDisplay }
    if mode == 1 { return windowID == nil ? "Choose a window…" : windowName }
    if mode == 2 {
      if let a = area {
        return "\(Int(a.width)) × \(Int(a.height)) pt  ·  \(screen?.localizedName ?? "Display")"
      }
      return "Select a region…"
    }
    guard let s = screen else { return "Choose a display…" }
    return
      "\(s.localizedName)   ·   \(Int(s.frame.width*s.backingScaleFactor)) × \(Int(s.frame.height*s.backingScaleFactor))"
  }
  var shortSource: String {
    if mode == 2, let area { return "\(Int(area.width)) × \(Int(area.height))" }
    if mode == 1 { return sourceLabel }
    return sourceLabel.components(separatedBy: "   ·   ").first ?? sourceLabel
  }
  func fitPanel(detail: Bool) {
    guard let window else { return }
    let h = PanelSize.height + (detail ? PanelSize.detail : 0)
    var rect = window.frame
    rect.size = NSSize(width: PanelSize.width, height: h)
    if let visible = window.screen?.visibleFrame {
      rect.origin.y = min(max(visible.minY, rect.minY), visible.maxY - h)
    }
    window.setFrame(rect, display: true)
    window.invalidateShadow()
  }
  var buttonTitle: String {
    if exporting { return "Compressing…" }
    if busy { return "Selecting…" }
    switch phase {
    case 1: return "Starting…"
    case 2: return "Stop"
    case 3: return "Saving…"
    default: return "Record"
    }
  }
  func select(_ idx: Int) {
    guard phase == 0 && !busy else { return }
    mode = idx
    message = nil
    if idx == 1 && windowID == nil || idx == 2 && area == nil { pick() }
  }
  func menu(_ choices: [(String, () -> Void)]) {
    let menu = NSMenu()
    for item in choices {
      let action = MenuAction(title: item.0, handler: item.1)
      menu.addItem(action)
    }
    menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
  }
  func openFolder() {
    do {
      try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
      NSWorkspace.shared.open(dir)
    } catch { message = error.localizedDescription }
  }
  func settings() {
    let section =
      permissions && mic && AVCaptureDevice.authorizationStatus(for: .audio) == .denied
      ? "Microphone" : "ScreenCapture"
    if let url = URL(
      string: "x-apple.systempreferences:com.apple.preference.security?Privacy_" + section)
    {
      NSWorkspace.shared.open(url)
    }
  }
  func pick() {
    guard phase == 0 && !busy else { return }
    if mode == 1 {
      busy = true
      message = nil
      Task { @MainActor in
        defer { busy = false }
        do {
          let data = try await content()
          let windows = data.windows.filter { w in
            w.isOnScreen && w.windowLayer == 0 && w.frame.width > 16 && w.frame.height > 16
              && w.owningApplication?.processID != getpid() && w.owningApplication != nil
          }
          if windows.isEmpty {
            message = "No visible windows found."
            return
          }
          menu(
            windows.map { w in
              let name =
                (w.owningApplication?.applicationName ?? "") + "  ·  "
                + (w.title?.isEmpty == false ? w.title! : "Window")
              return (
                String(name.prefix(66)),
                {
                  self.windowID = w.windowID
                  self.ownerPID = w.owningApplication?.processID
                  self.windowName = name
                  let scale = CGFloat(SCContentFilter(desktopIndependentWindow: w).pointPixelScale)
                  self.windowPixels = CGSize(width: w.frame.width * scale, height: w.frame.height * scale)
                }
              )
            })
        } catch { report(error) }
      }
    } else {
      let displays = NSScreen.screens
      let set: (NSScreen) -> Void = { s in
        if self.mode == 2 { self.pickArea(s); return }
        if self.screenID != s.displayID {
          self.screenID = s.displayID
          self.area = nil
          self.objectWillChange.send()
        }
      }
      if mode == 2, displays.count == 1, let s = displays.first {
        set(s)
      } else {
        menu(displays.map { s in
          ("\(s.localizedName)   ·   \(Int(s.frame.width * s.backingScaleFactor)) × \(Int(s.frame.height * s.backingScaleFactor))", { set(s) })
        })
      }
    }
  }
  func pickArea(_ screen: NSScreen) {
    busy = true
    let w = PickingWindow(
      contentRect: screen.frame, styleMask: .borderless, backing: .buffered, defer: false)
    w.setFrame(screen.frame, display: false)
    w.backgroundColor = .clear
    w.isOpaque = false
    w.level = .screenSaver
    w.hasShadow = false
    w.isReleasedWhenClosed = false
    let v = AreaPicker(frame: NSRect(origin: .zero, size: screen.frame.size))
    v.scale = screen.backingScaleFactor
    v.limit = limit
    let display = screen.displayID
    v.finish = { [weak self] rect in
      guard let self else { return }
      self.overlay?.orderOut(nil)
      self.overlay = nil
      self.commitArea(rect, on: display)
      self.busy = false
      self.show()
    }
    overlay = w
    w.contentView = v
    window?.orderOut(nil)
    w.makeKeyAndOrderFront(nil)
    w.makeFirstResponder(v)
  }
  func commitArea(_ rect: CGRect?, on display: CGDirectDisplayID) {
    // Escape or a too-small drag leaves the previous source intact.
    guard let rect else { return }
    screenID = display
    area = rect
  }
  func show() {
    #if !SELF_TEST
      NSApp.activate(ignoringOtherApps: true)
      window?.makeKeyAndOrderFront(nil)
    #endif
  }
  func key(_ down: Bool) {
    if !down {
      guard shortcutHeld else { return }
      shortcutHeld = false
      if phase == 1 { pendingRelease = true } else if phase == 2 { stop() }
      return
    }
    guard !busy && !shortcutHeld else { return }
    if hold && phase == 0 { shortcutHeld = true }
    toggle()
    if phase == 0 { shortcutHeld = false }
  }
  func toggle() {
    if phase == 2 {
      stop()
      return
    }
    guard phase == 0 && !busy else { return }
    if mode == 1 && windowID == nil || mode == 2 && area == nil || mode != 1 && screen == nil {
      show()
      pick()
      return
    }
    message = nil
    permissions = false
    pendingRelease = false
    saveOptions()
    guard let path = rr_begin(core, stamp.string(from: Date())) else {
      report(Failure("Could not create a file. Check free space and write permissions."))
      return
    }
    currentFile = URL(fileURLWithPath: String(cString: path))
    let attempt = currentFile
    phase = rr_phase(core)
    Task { @MainActor in
      guard currentFile == attempt, phase == 1 else { return }
      do { try await beginCapture() } catch {
        if currentFile == attempt { fail(error) }
      }
    }
  }
  @MainActor private func content() async throws -> SCShareableContent {
    if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
      permissions = true
      throw Failure("Allow screen recording, then reopen RustReel.")
    }
    return try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
  }
  @MainActor private func beginCapture() async throws {
    #if SELF_TEST
      guard mode == 1, !mic, !audio, !autoCopy, !cursor else {
        throw Failure("Invalid test configuration")
      }
      let data = try await SCShareableContent.currentProcess
    #else
      let data = try await content()
    #endif
    if mic {
      let allowed = await AVCaptureDevice.requestAccess(for: .audio)
      if !allowed {
        permissions = true
        throw Failure("Allow microphone access or turn off the microphone.")
      }
    }
    if pendingRelease { throw Failure("Hold the shortcut until recording starts.") }
    let filter: SCContentFilter
    let config = SCStreamConfiguration()
    var pixels: CGSize
    if mode == 1 {
      #if SELF_TEST
        let candidate = data.windows.first(where: {
          $0.windowID == windowID && $0.owningApplication?.processID == getpid() && $0.isOnScreen
        })
      #else
        let candidate = data.windows.first(where: {
          $0.windowID == windowID && $0.isOnScreen && $0.owningApplication?.processID == ownerPID
            && $0.owningApplication?.processID != getpid()
        })
      #endif
      guard let target = candidate else {
        windowID = nil
        windowPixels = nil
        throw Failure("Window unavailable. Choose another window.")
      }
      canShowCapsule = true
      filter = SCContentFilter(desktopIndependentWindow: target)
      let scale = CGFloat(filter.pointPixelScale)
      pixels = CGSize(width: target.frame.width * scale, height: target.frame.height * scale)
      windowPixels = pixels
      config.ignoreShadowsSingleWindow = true
    } else {
      guard let display = data.displays.first(where: { $0.displayID == screenID }) else {
        throw Failure("Display disconnected. Choose another display.")
      }
      let exclude = data.applications.filter { $0.processID == getpid() }
      canShowCapsule = !exclude.isEmpty
      filter = SCContentFilter(
        display: display, excludingApplications: exclude, exceptingWindows: [])
      let full = CGRect(x: 0, y: 0, width: display.width, height: display.height)
      let rect = (mode == 2 ? area ?? .zero : full)
      guard full.contains(rect), rect.width >= 16, rect.height >= 16 else {
        area = nil
        throw Failure("Select the region again.")
      }
      if mode == 2 { config.sourceRect = rect }
      let scale = CGFloat(filter.pointPixelScale)
      pixels = CGSize(width: rect.width * scale, height: rect.height * scale)
    }
    let size = Self.outputSize(pixels, limit: limit)
    config.width = Int(size.width)
    config.height = Int(size.height)
    config.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(fps))
    config.queueDepth = 4
    config.showsCursor = cursor
    config.capturesAudio = audio
    config.excludesCurrentProcessAudio = true
    config.captureMicrophone = mic
    let opts = SCRecordingOutputConfiguration()
    opts.outputURL = currentFile!
    opts.outputFileType = .mp4
    opts.videoCodecType = .h264
    let out = SCRecordingOutput(configuration: opts, delegate: self)
    let s = SCStream(filter: filter, configuration: config, delegate: self)
    stream = s
    output = out
    try s.addRecordingOutput(out)
    guard !pendingRelease else { throw Failure("Hold the shortcut until recording starts.") }
    window?.orderOut(nil)
    status?.button?.title = " …"
    watchdog("Timed out while starting capture.")
    try await s.startCapture()
  }
  func watchdog(_ text: String) {
    timeout?.cancel()
    let work = DispatchWorkItem { [weak self] in self?.fail(Failure(text)) }
    timeout = work
    DispatchQueue.main.asyncAfter(deadline: .now() + 20, execute: work)
  }
  func recordingOutputDidStartRecording(_ sender: SCRecordingOutput) {
    DispatchQueue.main.async { [self] in
      guard output === sender, rr_started(core) else { return }
      timeout?.cancel()
      phase = rr_phase(core)
      status?.button?.toolTip = "Stop recording"
      presentCapsule()
      tick()
      let clock = Timer(timeInterval: 1, repeats: true) { [weak self] _ in self?.tick() }
      clock.tolerance = 0.08
      RunLoop.main.add(clock, forMode: .common)
      timer = clock
      if pendingRelease || quitAfter { stop() }
    }
  }
  func tick() {
    guard phase == 2, capsule != nil || status?.button != nil else { return }
    let t = rr_elapsed(core)
    let clock = String(format: "%02lld:%02lld", t / 60, t % 60)
    if let button = status?.button {
      let title = " ◼ " + clock
      if button.title != title { button.title = title }
    }
    guard capsule != nil else { return }
    let bytes = output?.recordedFileSize ?? 0
    let size = bytes > 0 ? ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file) : ""
    meter.update(clock: clock, written: size)
  }
  func stop() {
    guard let s = stream, rr_stop(core) else { return }
    frozenSeconds = rr_elapsed(core)
    phase = rr_phase(core)
    timer?.invalidate()
    hideCapsule()
    status?.button?.title = " …"
    watchdog("Could not finish saving. Check Recordings.")
    s.stopCapture { [weak self] err in
      if let err {
        DispatchQueue.main.async { [weak self] in if self?.stream === s { self?.fail(err) } }
      }
    }
  }
  func stream(_ stream: SCStream, didStopWithError error: Error) {
    DispatchQueue.main.async { [self] in if self.stream === stream { fail(error) } }
  }
  func recordingOutput(_ sender: SCRecordingOutput, didFailWithError error: Error) {
    DispatchQueue.main.async { [self] in if output === sender { fail(error) } }
  }
  func recordingOutputDidFinishRecording(_ sender: SCRecordingOutput) {
    DispatchQueue.main.async { [self] in
      guard output === sender else { return }
      if phase == 2 {
        frozenSeconds = rr_elapsed(core)
        _ = rr_stop(core)
      }
      guard let pointer = rr_finish(core) else {
        fail(Failure("Incomplete clip. Partial data is in Recordings."))
        return
      }
      let original = URL(fileURLWithPath: String(cString: pointer))
      hideCapsule()
      timeout?.cancel()
      timer?.invalidate()
      output = nil
      stream = nil
      phase = 3
      copied = false
      let count = (try? original.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
      let cap = maxMB * 1_000_000
      if cap > 0 && count > cap {
        exporting = true
        status?.button?.title = " MP4…"
        Task { @MainActor in
          do {
            let shared = try await ShareCopy.sized(original, bytes: UInt64(cap))
            presentClip(shared, copy: autoCopy)
          } catch {
            message = "Size limit missed. The original was saved. Clipboard unchanged."
            presentClip(original, copy: false)
          }
        }
      } else {
        presentClip(original, copy: autoCopy)
      }
    }
  }
  func presentClip(_ file: URL, copy: Bool) {
    exporting = false
    last = file
    let size = (try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
    metadata =
      String(format: "%02lld:%02lld  ·  ", frozenSeconds / 60, frozenSeconds % 60)
      + ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file) + "  ·  MP4"
    if copy { copyLast() }
    reset()
  }
  func savedFile() -> URL? {
    guard let last, FileManager.default.fileExists(atPath: last.path) else {
      self.last = nil
      copied = false
      message = "This clip was moved or deleted."
      return nil
    }
    return last
  }
  func playLast() {
    if let file = savedFile(), !NSWorkspace.shared.open(file) { message = "Could not open this clip." }
  }
  func revealLast() {
    if let file = savedFile() { NSWorkspace.shared.activateFileViewerSelecting([file]) }
  }
  func copyLast() {
    guard let last = savedFile() else { return }
    let board = NSPasteboard.general
    board.clearContents()
    copied = board.writeObjects([last as NSURL])
    if !copied { message = "Saved the clip, but could not copy it." }
  }
  func report(_ e: Error) {
    message = e.localizedDescription
    show()
  }
  func fail(_ error: Error) {
    guard phase != 0 else { return }
    let active = stream
    stream = nil
    output = nil
    active?.stopCapture(completionHandler: { _ in })
    rr_abort(core)
    message = error.localizedDescription
    reset()
  }
  func reset() {
    hideCapsule()
    timeout?.cancel()
    timer?.invalidate()
    timer = nil
    stream = nil
    output = nil
    currentFile = nil
    phase = rr_phase(core)
    pendingRelease = false
    shortcutHeld = false
    status?.button?.title = ""
    status?.button?.toolTip = "RustReel"
    if quitAfter { NSApp.reply(toApplicationShouldTerminate: true) } else { show() }
  }
}

struct Failure: LocalizedError {
  let text: String
  init(_ text: String) { self.text = text }
  var errorDescription: String? { text }
}

final class MenuAction: NSMenuItem {
  let handler: () -> Void
  init(title: String, handler: @escaping () -> Void) {
    self.handler = handler
    super.init(title: title, action: #selector(performAction), keyEquivalent: "")
    target = self
  }
  required init(coder: NSCoder) { fatalError() }
  @objc func performAction() { handler() }
}
