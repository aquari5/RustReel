import AppKit
import SwiftUI

struct RecordingCapsule: View {
  @ObservedObject var model: Recorder
  var body: some View {
    HStack(spacing: 11) {
      Circle().fill(Color(red: 1, green: 0.23, blue: 0.18)).frame(width: 10, height: 10)
      Text(model.clock).font(.system(size: 15, weight: .semibold, design: .monospaced))
      if !model.written.isEmpty {
        Text(model.written).font(.system(size: 11, weight: .medium)).monospacedDigit()
          .foregroundStyle(muted)
      }
      Spacer(minLength: 0)
      Button(action: model.stop) {
        RoundedRectangle(cornerRadius: 3).fill(Color(white: 0.08)).frame(width: 11, height: 11)
          .frame(width: 30, height: 30).background(accent, in: Circle())
      }.buttonStyle(.plain).help("Stop recording").accessibilityLabel("Stop")
    }.padding(.leading, 16).padding(.trailing, 8).frame(width: 205, height: 46)
      .foregroundStyle(.white).background(Color(white: 0.09), in: Capsule())
      .overlay(Capsule().strokeBorder(Color.white.opacity(0.13)))
  }
}
extension Recorder {
  func presentCapsule() {
    guard showCapsule && canShowCapsule else { return }
    guard let frame = (mode == 1 ? NSScreen.main : screen)?.visibleFrame else { return }
    let rect = NSRect(x: frame.midX - 102, y: frame.minY + 24, width: 205, height: 46)
    let hud = NSPanel(
      contentRect: rect, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered,
      defer: false)
    hud.title = "RustReel · Recording"
    hud.isRestorable = false
    hud.isOpaque = false
    hud.backgroundColor = .clear
    hud.level = .floating
    hud.hasShadow = true
    hud.hidesOnDeactivate = false
    hud.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
    hud.isMovableByWindowBackground = true
    hud.isReleasedWhenClosed = false
    hud.contentView = NSHostingView(rootView: RecordingCapsule(model: self))
    capsule = hud
    hud.orderFrontRegardless()
  }
  func hideCapsule() {
    capsule?.orderOut(nil)
    capsule?.contentView = nil
    capsule = nil
  }
}
