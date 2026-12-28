import AppKit
import SwiftUI

let accent = Color(red: 1, green: 0.39, blue: 0.18)

struct Reel: View {
  var body: some View {
    Canvas { ctx, size in
      let d = min(size.width, size.height)
      ctx.scaleBy(x: d / 100, y: d / 100)
      var path = Path(ellipseIn: CGRect(x: 4, y: 4, width: 88, height: 88))
      path.addEllipse(in: CGRect(x: 43, y: 43, width: 10, height: 10))
      for i in 0..<5 {
        let t = Double(i) * Double.pi * 0.4 - Double.pi / 2
        path.addEllipse(in: CGRect(x: 37 + cos(t) * 26, y: 37 + sin(t) * 26, width: 22, height: 22))
      }
      ctx.fill(
        path,
        with: .linearGradient(
          Gradient(colors: [
            Color(red: 1, green: 0.6, blue: 0.23), accent,
            Color(red: 0.98, green: 0.24, blue: 0.11),
          ]), startPoint: .zero, endPoint: CGPoint(x: 78, y: 92)), style: FillStyle(eoFill: true))
      var tail = Path()
      tail.move(to: CGPoint(x: 55, y: 92))
      tail.addLine(to: CGPoint(x: 96, y: 92))
      tail.addLine(to: CGPoint(x: 96, y: 81))
      tail.addLine(to: CGPoint(x: 75, y: 81))
      tail.closeSubpath()
      ctx.fill(tail, with: .color(Color(red: 0.98, green: 0.24, blue: 0.11)))
    }
  }
}

struct BrandIcon: View {
  var body: some View {
    ZStack {
      RoundedRectangle(cornerRadius: 180, style: .continuous).fill(
        LinearGradient(
          colors: [Color(white: 0.22), Color(white: 0.055)], startPoint: .topLeading,
          endPoint: .bottomTrailing)
      )
      .overlay(
        RoundedRectangle(cornerRadius: 180, style: .continuous).stroke(
          Color.white.opacity(0.12), lineWidth: 6)
      )
      .frame(width: 824, height: 824).shadow(color: .black.opacity(0.3), radius: 18, y: 15)
      Reel().frame(width: 596, height: 596).offset(x: 9, y: 8)
    }.frame(width: 1024, height: 1024)
  }
}

// Keep the panel just large enough for the controls. Expand above the bar,
// leaving the Record button under the pointer when a clip is finalized.
enum PanelSize {
  static let width: CGFloat = 644
  static let height: CGFloat = 64
  static let detail: CGFloat = 58
  static let radius: CGFloat = 25
}

struct PanelSurface: View {
  @Environment(\.colorScheme) var scheme
  @Environment(\.accessibilityReduceTransparency) var solid
  var radius: CGFloat = PanelSize.radius

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
    let tint = scheme == .dark ? Color(white: 0.145) : Color(white: 0.985)
    shape.fill(tint.opacity(solid ? 1 : 0.80))
      .background(.regularMaterial, in: shape)
      .overlay(shape.strokeBorder(.white.opacity(scheme == .dark ? 0.16 : 0.7), lineWidth: 1))
      .overlay(shape.strokeBorder(.black.opacity(0.10), lineWidth: 0.5))
  }
}

final class PanelFlag: ObservableObject { @Published var value = false }

struct PanelButton<Content: View>: View {
  let name: String
  let help: String
  var selected = false
  var action: () -> Void
  @ViewBuilder let content: () -> Content
  @StateObject private var hover = PanelFlag()

  var body: some View {
    Button(action: action) {
      content()
        .frame(minWidth: 36, minHeight: 38)
        .contentShape(Rectangle())
        .background(
          Color.primary.opacity(selected ? (hover.value ? 0.15 : 0.105) : (hover.value ? 0.07 : 0)),
          in: RoundedRectangle(cornerRadius: 12, style: .continuous)
        )
    }
    .buttonStyle(.plain)
    .onHover { hover.value = $0 }
    .help(help)
    .accessibilityLabel(name)
    .accessibilityAddTraits(selected ? .isSelected : [])
  }
}

struct IconAction: View {
  let symbol: String
  let label: String
  var selected = false
  var action: () -> Void
  var body: some View {
    PanelButton(name: label, help: label, selected: selected, action: action) {
      Image(systemName: symbol).font(.system(size: 17, weight: .medium))
        .frame(width: 38, height: 38)
    }
  }
}

struct RecordControl: View {
  @ObservedObject var model: Recorder
  @StateObject private var hover = PanelFlag()
  @Environment(\.colorScheme) var scheme

  var body: some View {
    let stop = model.phase == 2
    let label = stop ? "Stop" : model.buttonTitle
    let dark = scheme == .dark
    Button(action: model.toggle) {
      HStack(spacing: 8) {
        if stop {
          RoundedRectangle(cornerRadius: 3).fill(Color.red).frame(width: 12, height: 12)
        } else if model.phase == 0 && !model.busy {
          Circle().fill(Color(red: 1, green: 0.295, blue: 0.2)).frame(width: 13, height: 13)
        }
        Text(label).font(.system(size: 14, weight: .semibold)).lineLimit(1)
          .minimumScaleFactor(0.82)
      }
      .padding(.horizontal, 7).frame(width: 106, height: 42)
      .foregroundStyle(dark ? Color(white: 0.1) : Color.white)
      .background((dark ? Color.white : Color(white: 0.115)).opacity(hover.value ? 0.82 : 1), in: Capsule())
      .contentShape(Capsule())
    }
    .buttonStyle(.plain).onHover { hover.value = $0 }
    .disabled(model.busy || model.phase == 1 || model.phase == 3)
    .help(model.hotkey ? "\(label)   ⌃⇧R" : label)
    .keyboardShortcut(.return, modifiers: [])
  }
}

struct RecordingOptions: View {
  @ObservedObject var model: Recorder
  @Environment(\.dismiss) private var dismiss

  private func option(_ title: String, _ symbol: String, _ value: Binding<Bool>) -> some View {
    HStack(spacing: 9) {
      Button { value.wrappedValue.toggle() } label: {
        HStack(spacing: 9) {
          Image(systemName: symbol).frame(width: 19).foregroundStyle(.secondary)
          Text(title)
          Spacer(minLength: 4)
        }.contentShape(Rectangle())
      }.buttonStyle(.plain).accessibilityHidden(true).focusable(false)
      Toggle(title, isOn: value).labelsHidden().toggleStyle(.switch).controlSize(.small)
    }
    .frame(height: 27)
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack {
        Text("Recording options").font(.headline)
        Spacer()
        if model.hotkey {
          Text("⌃ ⇧ R").font(.system(size: 12, weight: .medium)).foregroundStyle(.secondary)
            .padding(.horizontal, 7).padding(.vertical, 3)
            .background(.primary.opacity(0.065), in: RoundedRectangle(cornerRadius: 5))
            .help("Control + Shift + R")
        }
      }
      Divider()
      Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 9) {
        GridRow {
          Text("Resolution").frame(maxWidth: .infinity, alignment: .leading)
          Picker("Resolution", selection: $model.limit) {
            Text("720p").tag(1280)
            Text("1080p").tag(1920)
            Text("1440p").tag(2560)
            Text("4K").tag(3840)
          }.labelsHidden().frame(width: 136).help("Maximum output size. Smaller sources keep their size.")
        }
        GridRow {
          Text("Frame rate")
          Picker("Frame rate", selection: $model.fps) {
            Text("30 fps").tag(30)
            Text("60 fps").tag(60)
          }.labelsHidden().pickerStyle(.segmented).frame(width: 136)
        }
        GridRow {
          Text("File size limit")
          Picker("File size limit", selection: $model.maxMB) {
            Text("No limit").tag(0)
            ForEach([5, 10, 25, 50], id: \.self) { Text("\($0) MB").tag($0) }
          }.labelsHidden().frame(width: 136).help("Keep the original MP4 and make a smaller copy if needed.")
        }
      }
      if let output = model.plannedOutput {
        HStack {
          Text("Output size")
          Spacer()
          Text(output).monospacedDigit()
        }
        .font(.caption).foregroundStyle(.secondary)
        .help("Estimated from the selected source. Smaller sources are never enlarged.")
      }
      if model.maxMB > 0 {
        Text("The original is kept alongside the smaller copy.")
          .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
      }
      Divider()
      VStack(spacing: 5) {
        option("Show cursor", "cursorarrow", $model.cursor)
        option("Floating timer", "timer", $model.showCapsule)
        option("Copy after recording", "doc.on.doc", $model.autoCopy)
        option("Hold shortcut to record", "keyboard", $model.hold).disabled(!model.hotkey)
      }
      Divider()
      HStack {
        Button { dismiss(); model.openFolder() } label: {
          Label("Open recordings", systemImage: "folder")
        }
        Spacer()
        Button("Quit") { NSApp.terminate(nil) }.help("Quit RustReel")
      }
    }
    .padding(18).frame(width: 298)
    .onDisappear { model.saveOptions() }
  }
}

struct ClipResult: View {
  @ObservedObject var model: Recorder
  var body: some View {
    HStack(spacing: 6) {
      if let message = model.message {
        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange).frame(width: 32)
        Text(message).font(.system(size: 12)).lineLimit(3).help(message)
        Spacer(minLength: 2)
        if model.permissions {
          Button("Settings", action: model.settings)
        }
        IconAction(symbol: "xmark", label: "Dismiss message") { model.message = nil }
      } else if model.last != nil {
        Image(systemName: "checkmark.circle.fill").font(.system(size: 22))
          .foregroundStyle(.green).frame(width: 32)
        VStack(alignment: .leading, spacing: 2) {
          Text(model.copied ? "Copied to clipboard" : "Recording saved").font(.headline)
          Text(model.metadata).font(.caption).foregroundStyle(.secondary).monospacedDigit()
        }
        Spacer()
        IconAction(symbol: "play.fill", label: "Play", action: model.playLast)
        IconAction(symbol: "doc.on.doc", label: "Copy file") { model.copyLast() }
        IconAction(symbol: "folder", label: "Show in Finder", action: model.revealLast)
        Divider().frame(height: 20)
        IconAction(symbol: "xmark", label: "Dismiss recording") { model.last = nil }
      }
    }.padding(.horizontal, 16).frame(height: PanelSize.detail)
      .overlay(alignment: .bottom) { Divider().padding(.horizontal, 18) }
  }
}

struct Dashboard: View {
  @ObservedObject var model: Recorder
  @StateObject private var options = PanelFlag()

  private var hasDetail: Bool {
    model.phase == 0 && (model.message != nil || model.last != nil)
  }
  private var divider: some View {
    Divider().frame(height: 25).padding(.horizontal, 7)
  }
  private var sources: some View {
    HStack(spacing: 2) {
      ForEach(0..<3, id: \.self) { index in
        let label = ["Display", "Window", "Region"][index]
        let symbol = ["display", "macwindow", "viewfinder"][index]
        IconAction(symbol: symbol, label: label, selected: model.mode == index) {
          if model.mode == index { model.pick() } else { model.select(index) }
        }
      }
      PanelButton(name: "Change source, \(model.sourceLabel)", help: model.sourceLabel,
                  action: model.pick) {
        HStack(spacing: 7) {
          Text(model.shortSource).lineLimit(1).truncationMode(.middle)
            .font(.system(size: 13, weight: .medium))
          Image(systemName: "chevron.down").font(.system(size: 10, weight: .semibold))
            .foregroundStyle(.secondary)
        }.padding(.horizontal, 8).frame(width: 146)
      }
    }
  }
  private func audio(_ title: String, _ symbol: String, _ state: Binding<Bool>) -> some View {
    let on = state.wrappedValue
    return PanelButton(name: title, help: "\(title) — \(on ? "On" : "Off")", selected: on,
                       action: { state.wrappedValue.toggle() }) {
      Image(systemName: symbol).font(.system(size: 17, weight: .medium))
        .frame(width: 38, height: 38).foregroundStyle(on ? Color.primary : Color.secondary)
    }.accessibilityValue(on ? "On" : "Off")
  }

  var body: some View {
    VStack(spacing: 0) {
      if hasDetail { ClipResult(model: model) }
      HStack(spacing: 0) {
        PanelButton(name: "Close", help: "Close panel (Esc)", action: { model.window?.close() }) {
          Image(systemName: "xmark.circle.fill").font(.system(size: 18))
            .symbolRenderingMode(.hierarchical).foregroundStyle(.secondary)
        }.keyboardShortcut(.cancelAction)
        divider
        HStack(spacing: 0) {
          sources
          divider
          audio("System audio", model.audio ? "speaker.wave.2.fill" : "speaker.slash", $model.audio)
          audio("Microphone", model.mic ? "mic.fill" : "mic.slash", $model.mic)
          divider
          PanelButton(name: "Options", help: "Recording options", selected: options.value,
                      action: { options.value.toggle() }) {
            HStack(spacing: 6) {
              Text("Options").font(.system(size: 13, weight: .medium))
              Image(systemName: "chevron.down").font(.system(size: 10, weight: .semibold))
            }.frame(width: 83)
          }
          .popover(isPresented: $options.value, arrowEdge: .top) {
            RecordingOptions(model: model)
          }
        }.disabled(model.phase != 0 || model.busy)
        Spacer(minLength: 5)
        RecordControl(model: model)
      }
      .padding(.leading, 7).padding(.trailing, 11)
      .frame(height: PanelSize.height)
    }
    .frame(width: PanelSize.width)
    .background(PanelSurface())
    .onChange(of: hasDetail) { _, show in model.fitPanel(detail: show) }
    .onChange(of: model.phase) { _, _ in options.value = false }
  }
}
