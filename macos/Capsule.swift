import AppKit
import SwiftUI

// The hidden toolbar must not be invalidated by the timer or file-size counter.
final class CapsuleMeter: ObservableObject {
  @Published private(set) var value = (clock: "00:00", written: "")
  func update(clock: String, written: String) {
    if value != (clock, written) { value = (clock, written) }
  }
}

struct RecordingCapsule: View {
  @ObservedObject var meter: CapsuleMeter
  let stop: () -> Void
  init(model: Recorder) {
    meter = model.meter
    stop = { [weak model] in model?.stop() }
  }
  var body: some View {
    HStack(spacing: 11) {
      Circle().fill(Color(red: 1, green: 0.23, blue: 0.18)).frame(width: 10, height: 10)
      Text(meter.value.clock).font(.system(size: 15, weight: .semibold)).monospacedDigit()
      if !meter.value.written.isEmpty {
        Text(meter.value.written).font(.system(size: 11, weight: .medium)).monospacedDigit()
          .foregroundStyle(.secondary)
      }
      Spacer(minLength: 0)
      Button(action: stop) {
        RoundedRectangle(cornerRadius: 3).fill(Color.white).frame(width: 11, height: 11)
          .frame(width: 30, height: 30).background(.red, in: Circle())
      }.buttonStyle(.plain).help("Stop recording").accessibilityLabel("Stop")
    }.padding(.leading, 16).padding(.trailing, 8).frame(width: 205, height: 46)
      .background(PanelSurface(radius: 23)).clipShape(Capsule())
  }
}
extension Recorder {
  func presentCapsule() {
    guard showCapsule && canShowCapsule else { return }
    guard let frame = (mode == 1 ? NSScreen.main : screen)?.visibleFrame else { return }
    meter.update(clock: "00:00", written: "")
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
