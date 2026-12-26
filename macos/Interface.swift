import AppKit
import SwiftUI

final class HoverState: ObservableObject { @Published var value = false }
let accent = Color(red: 1, green: 0.39, blue: 0.18)
let muted = Color(white: 0.66)
let panel = Color(white: 0.132)
let edgeColor = Color.white.opacity(0.095)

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

struct ToolButton: View {
  let icon: String
  let tip: String
  let action: () -> Void
  @StateObject private var hovering = HoverState()
  var body: some View {
    Button(action: action) {
      Image(systemName: icon).font(.system(size: 15, weight: .medium))
        .frame(width: 32, height: 32).foregroundStyle(hovering.value ? Color.white : muted)
        .background(
          hovering.value ? Color.white.opacity(0.1) : Color.clear,
          in: RoundedRectangle(cornerRadius: 8)
        )
        .contentShape(Rectangle())
    }.buttonStyle(.plain).onHover { hovering.value = $0 }.help(tip).accessibilityLabel(tip)
  }
}

struct SourceTile: View {
  let icon: String
  let title: String
  let active: Bool
  let choose: () -> Void
  @StateObject private var hovering = HoverState()
  var body: some View {
    Button(action: choose) {
      VStack(spacing: 8) {
        Image(systemName: icon).font(.system(size: 21, weight: .medium)).frame(height: 24)
        Text(title).font(.system(size: 12, weight: .semibold))
      }
      .frame(maxWidth: .infinity).frame(height: 78)
      .foregroundStyle(active ? accent : Color(white: 0.85))
      .background(
        active ? accent.opacity(0.112) : (hovering.value ? Color.white.opacity(0.10) : panel),
        in: RoundedRectangle(cornerRadius: 13)
      )
      .overlay(
        RoundedRectangle(cornerRadius: 13).stroke(
          active ? accent.opacity(0.85) : edgeColor, lineWidth: 1)
      )
      .contentShape(Rectangle())
    }.buttonStyle(.plain).onHover { hovering.value = $0 }
      .accessibilityAddTraits(active ? .isSelected : [])
  }
}

struct SettingRow: View {
  let icon: String
  let title: String
  @Binding var enabled: Bool
  var body: some View {
    HStack(spacing: 11) {
      Image(systemName: icon).font(.system(size: 14)).frame(width: 20).foregroundStyle(
        Color(white: 0.8))
      Text(title).font(.system(size: 13, weight: .medium))
      Spacer()
      Toggle(title, isOn: $enabled).labelsHidden().toggleStyle(.switch).controlSize(.small).tint(
        accent)
    }.frame(height: 40).padding(.horizontal, 14)
  }
}

struct Dashboard: View {
  @ObservedObject var model: Recorder
  @StateObject private var hover = HoverState()
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack(spacing: 9) {
        Reel().frame(width: 32, height: 32)
        Text("RustReel").font(.system(size: 22, weight: .bold, design: .rounded)).tracking(-0.6)
        Spacer()
        ToolButton(icon: "folder", tip: "Open recordings", action: model.openFolder)
        ToolButton(icon: "ellipsis.circle", tip: "Options and shortcuts", action: model.options)
      }.padding(.bottom, 22)
      VStack(spacing: 12) {
        HStack(spacing: 10) {
          SourceTile(icon: "display", title: "Display", active: model.mode == 0) { model.select(0) }
          SourceTile(icon: "macwindow", title: "Window", active: model.mode == 1) {
            model.select(1)
          }
          SourceTile(icon: "viewfinder", title: "Region", active: model.mode == 2) {
            model.select(2)
          }
        }
        Button(action: model.pick) {
          HStack(spacing: 9) {
            Image(systemName: ["display", "macwindow", "rectangle.dashed"][model.mode])
              .foregroundStyle(muted)
            Text(model.sourceLabel).font(.system(size: 13, weight: .medium)).lineLimit(1)
              .truncationMode(.middle)
            Spacer()
            Image(systemName: "chevron.up.chevron.down").font(.system(size: 11, weight: .medium))
              .foregroundStyle(muted)
          }.padding(.horizontal, 14).frame(height: 40)
            .background(panel, in: RoundedRectangle(cornerRadius: 10)).overlay(
              RoundedRectangle(cornerRadius: 10).stroke(edgeColor)
            )
            .contentShape(Rectangle())
        }.buttonStyle(.plain).help("Change capture source")
        VStack(spacing: 0) {
          SettingRow(icon: "speaker.wave.2", title: "System audio", enabled: $model.audio)
          Divider().padding(.leading, 44)
          SettingRow(icon: "mic", title: "Microphone", enabled: $model.mic)
          Divider().padding(.leading, 44)
          SettingRow(icon: "cursorarrow", title: "Cursor", enabled: $model.cursor)
        }.background(panel, in: RoundedRectangle(cornerRadius: 12)).overlay(
          RoundedRectangle(cornerRadius: 12).stroke(edgeColor))
        HStack(spacing: 8) {
          Text("MP4").font(.system(size: 12, weight: .bold)).foregroundStyle(muted)
          Picker("File size limit", selection: $model.maxMB) {
            Text("No limit").tag(0)
            ForEach([5, 10, 25, 50], id: \.self) { value in Text("\(value) MB").tag(value) }
          }.labelsHidden().frame(width: 98).help(
            "Keep the original MP4 and make a smaller copy if needed.")
          Spacer()
          Picker("Resolution", selection: $model.limit) {
            Text("720p").tag(1280)
            Text("1080p").tag(1920)
            Text("1440p").tag(2560)
            Text("4K").tag(3840)
          }.labelsHidden().frame(width: 92).help(
            "Maximum output size. Smaller sources stay at their original resolution.")
          Picker("Frame rate", selection: $model.fps) {
            Text("30 fps").tag(30)
            Text("60 fps").tag(60)
          }.labelsHidden().frame(width: 86)
        }.padding(.horizontal, 4).frame(height: 32)
      }.disabled(model.phase != 0 || model.busy)
      Spacer(minLength: 10)
      if let message = model.message {
        HStack(spacing: 8) {
          Image(systemName: "exclamationmark.triangle").foregroundStyle(accent)
          Text(message).font(.system(size: 11)).lineLimit(3).help(message)
          Spacer()
          if model.permissions {
            Button("Settings", action: model.settings).controlSize(.small)
          }
          Button(action: { model.message = nil }) { Image(systemName: "xmark") }.buttonStyle(.plain)
        }.frame(height: 54)
      } else if let last = model.last {
        HStack(spacing: 9) {
          Image(systemName: "checkmark.circle.fill").font(.system(size: 20)).foregroundStyle(
            Color.mint)
          VStack(alignment: .leading, spacing: 2) {
            Text(model.copied ? "Copied to clipboard" : "Recording saved").font(
              .system(size: 12, weight: .semibold))
            Text(model.metadata).font(.system(size: 11)).foregroundStyle(muted)
          }
          Spacer()
          ToolButton(icon: "play.fill", tip: "Play") { NSWorkspace.shared.open(last) }
          ToolButton(icon: "doc.on.doc", tip: "Copy file") { model.copyLast() }
          ToolButton(icon: "magnifyingglass", tip: "Show in Finder") {
            NSWorkspace.shared.activateFileViewerSelecting([last])
          }
        }.frame(height: 54)
      } else {
        HStack(spacing: 7) {
          Image(systemName: model.maxMB > 0 ? "square.and.arrow.down.on.square" : "internaldrive")
          Text(model.maxMB > 0 ? "Keep original" : "Save locally").font(
            .system(size: 12, weight: .medium))
          Spacer()
          Text(
            model.autoCopy
              ? (model.maxMB > 0 ? "Copy up to \(model.maxMB) MB" : "Copy after recording")
              : "File only"
          ).font(.system(size: 12))
          Image(systemName: model.autoCopy ? "doc.on.doc" : "folder")
        }.foregroundStyle(muted).padding(.horizontal, 4).frame(height: 54)
      }
      Button(action: model.toggle) {
        HStack(spacing: 9) {
          Image(systemName: model.phase == 2 ? "stop.fill" : "record.circle").font(
            .system(size: 18, weight: .semibold))
          Text(model.buttonTitle).font(.system(size: 15, weight: .bold))
          if model.hotkey && (model.phase == 0 || model.phase == 2) {
            Text("⌃ ⇧ R").font(.system(size: 12, weight: .semibold)).padding(.horizontal, 6)
              .padding(.vertical, 3)
              .background(Color.black.opacity(0.1), in: RoundedRectangle(cornerRadius: 5))
          }
        }
        .foregroundStyle(Color(white: 0.06)).frame(maxWidth: .infinity).frame(height: 50)
        .background(
          LinearGradient(
            colors: [Color(red: 1, green: 0.53, blue: 0.25), accent], startPoint: .leading,
            endPoint: .trailing), in: RoundedRectangle(cornerRadius: 13)
        )
        .brightness(hover.value ? 0.055 : 0).contentShape(Rectangle())
      }.buttonStyle(.plain).onHover { hover.value = $0 }.disabled(
        model.busy || model.phase == 1 || model.phase == 3)
    }.padding(.horizontal, 24).padding(.bottom, 24).padding(.top, 40)
      .frame(width: 406, height: 548)
      .background(
        LinearGradient(
          colors: [Color(white: 0.098), Color(white: 0.065)], startPoint: .top, endPoint: .bottom)
      )
      .foregroundStyle(.white).preferredColorScheme(.dark)
  }
}
