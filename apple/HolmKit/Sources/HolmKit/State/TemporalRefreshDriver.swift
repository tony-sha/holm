import Foundation

/// Drives lightweight refreshes based on the current `ResolvedArena.refreshPolicy`,
/// skipping ticks whenever the user has active focus or an ongoing gesture.
@MainActor
public final class TemporalRefreshDriver {
    private var scheduledTask: Task<Void, Never>?
    private var currentPolicy: RefreshPolicy = .onMutationOnly
    private let minuteTickInterval: Duration

    public init(minuteTickInterval: Duration = .seconds(60)) {
        self.minuteTickInterval = minuteTickInterval
    }

    public func updatePolicy(
        _ policy: RefreshPolicy,
        shouldSkip: @escaping @MainActor () -> Bool,
        onRefresh: @escaping @MainActor () async -> Void
    ) {
        if scheduledTask != nil && policy == currentPolicy {
            return
        }
        stop()
        currentPolicy = policy

        switch policy {
        case .onMutationOnly:
            return
        case .onMinuteTick:
            scheduledTask = Task { @MainActor [minuteTickInterval] in
                while !Task.isCancelled {
                    try? await Task.sleep(for: minuteTickInterval)
                    if Task.isCancelled { break }
                    if !shouldSkip() {
                        await onRefresh()
                    }
                }
            }
        case .onDayBoundary:
            scheduledTask = Task { @MainActor in
                while !Task.isCancelled {
                    let delay = Self.secondsUntilNextMidnight()
                    try? await Task.sleep(for: .seconds(delay))
                    if Task.isCancelled { break }
                    if !shouldSkip() {
                        await onRefresh()
                    }
                }
            }
        }
    }

    public func stop() {
        scheduledTask?.cancel()
        scheduledTask = nil
    }

    public static func secondsUntilNextMidnight(from now: Date = Date(), calendar: Calendar = .current) -> TimeInterval {
        let startOfToday = calendar.startOfDay(for: now)
        guard let nextMidnight = calendar.date(byAdding: .day, value: 1, to: startOfToday) else {
            return 86_400
        }
        return max(1, nextMidnight.timeIntervalSince(now) + 1)
    }
}
