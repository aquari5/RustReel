import AppKit

final class AreaPicker: NSView {
  private var anchor: NSPoint?
  private var selection = NSRect.zero
  var scale: CGFloat = 1
  var limit = 1920
  var finish: ((NSRect?) -> Void)?
  override var acceptsFirstResponder: Bool { true }
  override func resetCursorRects() { addCursorRect(bounds, cursor: .crosshair) }
  override func draw(_ dirtyRect: NSRect) {
    NSColor.black.withAlphaComponent(0.52).setFill()
    bounds.fill()
    if selection.width > 0 {
      NSColor.clear.setFill()
      selection.fill(using: .copy)
      NSColor.systemOrange.setStroke()
      NSBezierPath(rect: selection).stroke()
    }
    let title: String
    if anchor == nil {
      title = "Drag to select a region  ·  Esc to cancel"
    } else if selection.width < 16 || selection.height < 16 {
      title = "Drag a larger region"
    } else {
      let pixels = CGSize(width: selection.width * scale, height: selection.height * scale)
      let size = Recorder.outputSize(pixels, limit: limit)
      title = "\(Int(size.width)) × \(Int(size.height)) px  ·  Esc to cancel"
    }
    let label = NSAttributedString(
      string: title,
      attributes: [
        .foregroundColor: NSColor.white, .font: NSFont.systemFont(ofSize: 14, weight: .semibold),
      ])
    let size = label.size()
    let box = NSRect(
      x: (bounds.width - size.width) / 2 - 12, y: bounds.height - 85, width: size.width + 24,
      height: 36)
    NSColor.black.withAlphaComponent(0.82).setFill()
    NSBezierPath(roundedRect: box, xRadius: 10, yRadius: 10).fill()
    label.draw(at: NSPoint(x: box.minX + 12, y: box.midY - size.height / 2))
  }
  override func mouseDown(with event: NSEvent) { anchor = event.locationInWindow }
  override func mouseDragged(with event: NSEvent) {
    guard let a = anchor else { return }
    let p = event.locationInWindow
    selection =
      NSRect(x: min(a.x, p.x), y: min(a.y, p.y), width: abs(a.x - p.x), height: abs(a.y - p.y))
      .intersection(bounds).integral
    needsDisplay = true
  }
  override func mouseUp(with event: NSEvent) {
    mouseDragged(with: event)
    guard selection.width >= 16 && selection.height >= 16 else {
      finish?(nil)
      return
    }
    finish?(
      NSRect(
        x: selection.minX, y: bounds.height - selection.maxY, width: selection.width,
        height: selection.height))
  }
  override func keyDown(with event: NSEvent) { if event.keyCode == 53 { finish?(nil) } }
}
final class PickingWindow: NSWindow { override var canBecomeKey: Bool { true } }
extension NSScreen {
  var displayID: CGDirectDisplayID {
    (deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value ?? 0
  }
}
