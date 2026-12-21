import SwiftUI

/// Unified Reduce Motion helper shared across Holm v0.5.0 animations (INV-11).
///
/// When the user enables System Accessibility → Reduce Motion, micro-interactions
/// (charge rings, particles, 3D flips, spring bounces, vinyl spins) degrade cleanly
/// to instant transitions or subtle opacity fades.
public enum HolmReducedMotion {
    /// Returns `nil` when Reduce Motion is enabled so state updates apply instantaneously,
    /// otherwise returns the provided `animation`.
    public static func animation(_ animation: Animation, reduceMotion: Bool) -> Animation? {
        reduceMotion ? nil : animation
    }

    /// Returns a subtle opacity fade when Reduce Motion is enabled, otherwise `animation`.
    public static func gentleAnimation(
        _ animation: Animation,
        reduceMotion: Bool,
        fallbackDuration: Double = 0.12
    ) -> Animation {
        reduceMotion ? .easeOut(duration: fallbackDuration) : animation
    }

    /// Executes `body` inside `withAnimation` only when Reduce Motion is disabled.
    @MainActor
    public static func perform<Result>(
        _ animation: Animation,
        reduceMotion: Bool,
        _ body: () throws -> Result
    ) rethrows -> Result {
        if reduceMotion {
            return try body()
        }
        return try withAnimation(animation, body)
    }
}

/// ViewModifier that exposes a clean Reduce Motion-aware animation trigger.
public struct HolmReducedMotionModifier<Value: Equatable>: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let animation: Animation
    let value: Value

    public init(animation: Animation, value: Value) {
        self.animation = animation
        self.value = value
    }

    public func body(content: Content) -> some View {
        content.animation(HolmReducedMotion.animation(animation, reduceMotion: reduceMotion), value: value)
    }
}

public extension View {
    /// Applies `animation` for `value` only when Accessibility Reduce Motion is off.
    func holmMotionAnimation<Value: Equatable>(_ animation: Animation, value: Value) -> some View {
        modifier(HolmReducedMotionModifier(animation: animation, value: value))
    }
}
