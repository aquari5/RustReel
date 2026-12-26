import SwiftUI

// Draw the README artwork with the same vector mark as the recorder.
struct ProjectBanner: View {
  var body: some View {
    ZStack(alignment: .leading) {
      Color(red: 0.06, green: 0.062, blue: 0.074)
      RadialGradient(
        colors: [Color(red: 0.45, green: 0.15, blue: 0.07), .clear],
        center: UnitPoint(x: 0.84, y: 0.56), startRadius: 2, endRadius: 267)
      Canvas { context, _ in
        let center = CGPoint(x: 478, y: 105)
        for i in 0..<90 {
          let angle = Double(i) * .pi / 45
          var line = Path()
          let inner = i.isMultiple(of: 5) ? 102.0 : 107.0
          line.move(to: CGPoint(x: center.x + inner * cos(angle), y: center.y + inner * sin(angle)))
          line.addLine(to: CGPoint(x: center.x + 111 * cos(angle), y: center.y + 111 * sin(angle)))
          context.stroke(
            line, with: .color(.white.opacity(i.isMultiple(of: 5) ? 0.43 : 0.18)), lineWidth: 0.9)
        }
        for r: CGFloat in [92, 123, 146, 171, 201] {
          context.stroke(
            Path(ellipseIn: CGRect(x: center.x - r, y: center.y - r, width: 2 * r, height: 2 * r)),
            with: .color(.white.opacity(0.10)), lineWidth: 0.5)
        }
      }
      Reel().frame(width: 145, height: 145).position(x: 481, y: 108)
      VStack(alignment: .leading, spacing: 8) {
        Text("RustReel").font(.system(size: 56, weight: .bold, design: .rounded)).tracking(-2.2)
          .foregroundStyle(.white)
        Text("Record. Copy. Paste.").font(.system(size: 20, weight: .medium, design: .rounded))
          .foregroundStyle(Color(white: 0.79))
      }.padding(.leading, 43).offset(y: -4)
    }.frame(width: 640, height: 210).clipped()
  }
}
