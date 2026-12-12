import SwiftUI

/// The glass orb from the desktop app: clear and quiet when idle, lit blue
/// with rings that follow the voice while recording.
struct OrbView: View {
    var level: Double
    var active: Bool
    var size: CGFloat = 132

    private var rim: Color { active ? Color(hex: 0x3F93FF) : Color(hex: 0xC9D6FF) }
    private var glow: Color { active ? Color(hex: 0xA57CFF) : Color(hex: 0x9FB4FF) }
    private var deep: Color { active ? Color(hex: 0x0A1A86) : Color(hex: 0x0E1640) }

    var body: some View {
        TimelineView(.animation(paused: !active)) { context in
            let time = context.date.timeIntervalSinceReferenceDate
            ZStack {
                if active {
                    ForEach(0..<3, id: \.self) { ring in
                        let phase = (time / 1.5 + Double(ring) / 3).truncatingRemainder(dividingBy: 1)
                        Circle()
                            .stroke(Color(hex: 0x8FB4FF), lineWidth: 1)
                            .scaleEffect(1 + (0.22 + 0.26 * level) * phase)
                            .opacity((0.12 + 0.6 * level) * (1 - phase))
                    }
                }
                Circle()
                    .fill(LinearGradient(colors: [rim, glow], startPoint: .topLeading, endPoint: .bottomTrailing))
                    .opacity(active ? 1 : 0.55)
                Circle()
                    .fill(RadialGradient(
                        colors: [deep.opacity(0.9), deep.opacity(0.75), deep.opacity(0)],
                        center: UnitPoint(x: 0.47, y: 0.46),
                        startRadius: 0,
                        endRadius: size * 0.5
                    ))
                Circle()
                    .strokeBorder(
                        LinearGradient(colors: [.white, rim, glow], startPoint: .topLeading, endPoint: .bottomTrailing),
                        lineWidth: max(1, size * 0.022)
                    )
                Ellipse()
                    .fill(Color.white.opacity(0.5))
                    .frame(width: size * 0.2, height: size * 0.09)
                    .rotationEffect(.degrees(-38))
                    .offset(x: -size * 0.17, y: -size * 0.24)
                    .blur(radius: size * 0.015)
            }
            .frame(width: size, height: size)
            .scaleEffect(1 + 0.07 * (active ? level : 0))
            .shadow(color: rim.opacity(active ? 0.8 : 0.3), radius: active ? 18 : 8)
        }
    }
}
