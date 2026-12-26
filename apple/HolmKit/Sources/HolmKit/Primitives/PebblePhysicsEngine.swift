import CoreGraphics
import Foundation

// MARK: - Models

/// Curated glass vessel silhouette for `PebbleJar`.
public enum PebbleJarShape: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case mason
    case flask
    case pill

    public init(rawShape: String) {
        switch rawShape.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "flask":
            self = .flask
        case "pill":
            self = .pill
        default:
            self = .mason
        }
    }
}

/// Record item fed into `PebblePhysicsEngine` and `PebbleJarView`.
public struct PebbleItemModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let label: String
    public let value: Double
    public let tone: SemanticTone
    public let dateLabel: String?

    public var id: String { recordId }

    public init(
        recordId: String,
        label: String,
        value: Double = 1.0,
        tone: SemanticTone = .accent,
        dateLabel: String? = nil
    ) {
        self.recordId = recordId
        self.label = label
        self.value = value.isFinite ? value : 1.0
        self.tone = tone
        self.dateLabel = dateLabel
    }
}

/// Mutable physics state for a single circular pebble inside `PebblePhysicsEngine`.
public struct PebbleBody: Identifiable, Sendable, Equatable {
    public let id: String
    public let recordId: String
    public let label: String
    public let dateLabel: String?
    public let tone: SemanticTone
    public var x: Double
    public var y: Double
    public var vx: Double
    public var vy: Double
    public var radius: Double
    public var rotation: Double
    public var omega: Double
    public var resting: Bool

    public init(
        recordId: String,
        label: String,
        dateLabel: String? = nil,
        tone: SemanticTone,
        x: Double,
        y: Double,
        vx: Double = 0.0,
        vy: Double = 0.0,
        radius: Double,
        rotation: Double = 0.0,
        omega: Double = 0.0,
        resting: Bool = false
    ) {
        self.id = recordId
        self.recordId = recordId
        self.label = label
        self.dateLabel = dateLabel
        self.tone = tone
        self.x = x
        self.y = y
        self.vx = vx
        self.vy = vy
        self.radius = radius
        self.rotation = rotation
        self.omega = omega
        self.resting = resting
    }
}

// MARK: - Deterministic 2D Rigid-Body Physics Engine

/// Lightweight, deterministic pure-Swift 2D circle-collision physics engine for `PebbleJar`.
///
/// Guarantees:
/// - Hard cap of `60` pebbles (`overflowCount` exposes truncated remainder for `+N` badge).
/// - Zero third-party dependencies, zero RNG (FNV-1a deterministic seeding matching `holm-runtime`).
/// - Fixed timestep `1/120s` with up to 3 substeps per frame and 2 positional relaxation passes.
/// - Auto-sleeps once all bodies satisfy `|vx| + |vy| < 4 pt/s` for `0.4s` (0% idle CPU).
/// - Zero `NaN` or infinite coordinates, zero wall/floor/pebble penetration under clamping.
public struct PebblePhysicsEngine: Sendable, Equatable {
    public static let maxPebbles: Int = 60
    public static let fixedDeltaTime: Double = 1.0 / 120.0
    public static let maxSubstepsPerFrame: Int = 3
    public static let gravity: Double = 1_280.0
    public static let restitution: Double = 0.42
    public static let tangentialDamping: Double = 0.88
    public static let angularDamping: Double = 0.90
    public static let relaxationIterations: Int = 2
    public static let sleepSpeedThreshold: Double = 4.0
    public static let sleepHoldDuration: Double = 0.4
    public static let maxPreSettleSteps: Int = 420

    public private(set) var bodies: [PebbleBody] = []
    public private(set) var overflowCount: Int = 0
    public private(set) var boundsWidth: Double
    public private(set) var boundsHeight: Double
    public private(set) var jarShape: PebbleJarShape
    public private(set) var isSleeping: Bool = true
    public private(set) var calmDuration: Double = 0.0
    public private(set) var grabbedRecordId: String?
    private var accumulator: Double = 0.0

    public init(
        items: [PebbleItemModel] = [],
        capacity: Int = maxPebbles,
        width: Double = 280.0,
        height: Double = 320.0,
        jarShape: PebbleJarShape = .mason,
        preSettle: Bool = false
    ) {
        self.boundsWidth = Self.sanitizeDimension(width, fallback: 280.0)
        self.boundsHeight = Self.sanitizeDimension(height, fallback: 320.0)
        self.jarShape = jarShape
        updateItems(items, capacity: capacity, preSettle: preSettle)
    }

    // MARK: - Deterministic Hashing

    /// FNV-1a 64-bit hash identical to `crates/holm-runtime/src/primitives_v10.rs`.
    public static func fnv1aHash(_ text: String) -> UInt64 {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0100_0000_01b3
        }
        return hash
    }

    // MARK: - Item & Container Management

    public mutating func updateItems(
        _ items: [PebbleItemModel],
        capacity: Int = maxPebbles,
        preSettle: Bool = false
    ) {
        let clampedCap = max(1, min(Self.maxPebbles, capacity))
        overflowCount = max(0, items.count - clampedCap)
        let visible = Array(items.prefix(clampedCap))

        if visible.isEmpty {
            bodies = []
            isSleeping = true
            calmDuration = 0.0
            accumulator = 0.0
            return
        }

        let existingById = Dictionary(bodies.map { ($0.recordId, $0) }, uniquingKeysWith: { first, _ in first })
        let baseRadiusScale = min(boundsWidth, boundsHeight)
        var nextBodies: [PebbleBody] = []
        nextBodies.reserveCapacity(visible.count)

        var addedAny = false
        for (index, item) in visible.enumerated() {
            if !preSettle, let existing = existingById[item.recordId] {
                var preserved = existing
                preserved = PebbleBody(
                    recordId: item.recordId,
                    label: item.label,
                    dateLabel: item.dateLabel,
                    tone: item.tone,
                    x: preserved.x,
                    y: preserved.y,
                    vx: preserved.vx,
                    vy: preserved.vy,
                    radius: preserved.radius,
                    rotation: preserved.rotation,
                    omega: preserved.omega,
                    resting: preserved.resting
                )
                nextBodies.append(preserved)
                continue
            }

            addedAny = true
            let hash = Self.fnv1aHash(item.recordId)
            let fracX = Double(hash & 0xffff) / 65_535.0
            let fracR = Double((hash >> 16) & 0xff) / 255.0
            let valueBoost = item.value.isFinite && item.value > 0
                ? min(0.012, log10(1.0 + item.value) * 0.004)
                : 0.0
            let crowdScale = visible.count > 36 ? 0.78 : (visible.count > 20 ? 0.88 : 1.0)
            let radiusNorm = max(0.050, min(0.085, (0.058 + fracR * 0.022 + valueBoost) * crowdScale))
            let radius = max(11.0, min(32.0, radiusNorm * baseRadiusScale))
            let spawnY = max(radius + 10.0, 26.0 + Double(index % 12) * radius * 0.92)
            let xBounds = interiorXBounds(atY: spawnY, radius: radius)
            let span = max(0.0, xBounds.maxX - xBounds.minX)
            let spawnX = xBounds.minX + fracX * span
            let rot = (Double((hash >> 24) & 0xff) / 255.0 - 0.5) * 0.52

            nextBodies.append(
                PebbleBody(
                    recordId: item.recordId,
                    label: item.label,
                    dateLabel: item.dateLabel,
                    tone: item.tone,
                    x: Self.clampFinite(spawnX, min: xBounds.minX, max: xBounds.maxX, fallback: boundsWidth * 0.5),
                    y: Self.clampFinite(spawnY, min: radius + 6.0, max: floorY - radius, fallback: radius + 12.0),
                    vx: 0.0,
                    vy: 0.0,
                    radius: radius,
                    rotation: rot,
                    omega: 0.0,
                    resting: false
                )
            )
        }

        let topologyChanged = bodies.count != nextBodies.count
        bodies = nextBodies
        if preSettle {
            settleDeterministically()
        } else if addedAny || topologyChanged {
            wake()
        }
    }

    public mutating func resize(width: Double, height: Double, jarShape: PebbleJarShape? = nil, preSettle: Bool = false) {
        let newW = Self.sanitizeDimension(width, fallback: boundsWidth)
        let newH = Self.sanitizeDimension(height, fallback: boundsHeight)
        let shapeChanged = jarShape.map { $0 != self.jarShape } ?? false
        let sizeChanged = abs(newW - boundsWidth) > 0.5 || abs(newH - boundsHeight) > 0.5
        guard sizeChanged || shapeChanged else { return }

        let sx = newW / max(1.0, boundsWidth)
        let sy = newH / max(1.0, boundsHeight)
        let sr = min(sx, sy)
        boundsWidth = newW
        boundsHeight = newH
        if let jarShape {
            self.jarShape = jarShape
        }

        for i in bodies.indices {
            bodies[i].radius = Self.clampFinite(bodies[i].radius * sr, min: 10.0, max: 32.0, fallback: 16.0)
            bodies[i].x = Self.clampFinite(bodies[i].x * sx, min: bodies[i].radius, max: max(bodies[i].radius, boundsWidth - bodies[i].radius), fallback: boundsWidth * 0.5)
            bodies[i].y = Self.clampFinite(bodies[i].y * sy, min: bodies[i].radius, max: max(bodies[i].radius, floorY - bodies[i].radius), fallback: floorY * 0.5)
            clampBodyToJar(at: i)
        }
        resolvePairwiseRelaxation()
        if preSettle {
            settleDeterministically()
        } else {
            wake()
        }
    }

    public mutating func wake() {
        isSleeping = false
        calmDuration = 0.0
        for i in bodies.indices {
            bodies[i].resting = false
        }
    }

    /// Deterministic palette index keyed by habit/category label so identical habits share one color.
    public static func habitColorIndex(for label: String, paletteCount: Int) -> Int {
        guard paletteCount > 0 else { return 0 }
        let key = label.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return Int(fnv1aHash(key.isEmpty ? "default" : key) % UInt64(paletteCount))
    }

    /// Grabs the pebble under `point` for direct dragging/flinging. Returns the grabbed body if hit.
    @discardableResult
    public mutating func beginDrag(at point: CGPoint) -> PebbleBody? {
        guard let hit = hitTest(point: point, touchMargin: 10.0) else { return nil }
        grabbedRecordId = hit.recordId
        wake()
        if let idx = bodies.firstIndex(where: { $0.recordId == hit.recordId }) {
            bodies[idx].vx = 0
            bodies[idx].vy = 0
            bodies[idx].omega = 0
        }
        return hit
    }

    /// Moves the currently grabbed pebble toward `point` within jar walls, nudging neighbors aside.
    public mutating func updateDrag(to point: CGPoint, velocity: CGSize) {
        guard let grabbedId = grabbedRecordId,
              let idx = bodies.firstIndex(where: { $0.recordId == grabbedId }),
              point.x.isFinite, point.y.isFinite else {
            return
        }
        wake()
        bodies[idx].x = Self.clampFinite(Double(point.x), min: bodies[idx].radius, max: max(bodies[idx].radius, boundsWidth - bodies[idx].radius), fallback: bodies[idx].x)
        bodies[idx].y = Self.clampFinite(Double(point.y), min: ceilingY + bodies[idx].radius, max: max(ceilingY + bodies[idx].radius, floorY - bodies[idx].radius), fallback: bodies[idx].y)
        bodies[idx].vx = Self.clampFinite(Double(velocity.width), min: -650, max: 650, fallback: 0) * 0.35
        bodies[idx].vy = Self.clampFinite(Double(velocity.height), min: -650, max: 650, fallback: 0) * 0.35
        clampBodyToJar(at: idx)

        // Part neighboring pebbles naturally as the user drags through the stack.
        let gx = bodies[idx].x
        let gy = bodies[idx].y
        let gr = bodies[idx].radius
        for j in bodies.indices where j != idx {
            let dx = bodies[j].x - gx
            let dy = bodies[j].y - gy
            let minDist = gr + bodies[j].radius
            let distSq = dx * dx + dy * dy
            if distSq < minDist * minDist {
                let dist = sqrt(max(1e-6, distSq))
                let nx = distSq > 1e-6 ? dx / dist : 1.0
                let ny = distSq > 1e-6 ? dy / dist : 0.0
                let push = (minDist - dist)
                bodies[j].x += nx * push
                bodies[j].y += ny * push
                bodies[j].vx = Self.clampFinite(bodies[j].vx + nx * 160.0 + bodies[idx].vx * 0.4, min: -900, max: 900, fallback: 0)
                bodies[j].vy = Self.clampFinite(bodies[j].vy + ny * 160.0 + bodies[idx].vy * 0.4, min: -900, max: 900, fallback: 0)
                clampBodyToJar(at: j)
            }
        }
        sanitizeAllBodies()
    }

    /// Releases the currently grabbed pebble with clamped fling velocity so it bounces and settles.
    public mutating func endDrag(velocity: CGSize) {
        guard let grabbedId = grabbedRecordId else { return }
        grabbedRecordId = nil
        guard let idx = bodies.firstIndex(where: { $0.recordId == grabbedId }) else { return }
        wake()
        let vx = Self.clampFinite(Double(velocity.width), min: -950.0, max: 950.0, fallback: 0.0)
        let vy = Self.clampFinite(Double(velocity.height), min: -980.0, max: 950.0, fallback: 0.0)
        bodies[idx].vx = vx
        bodies[idx].vy = vy
        bodies[idx].omega = Self.clampFinite(vx / max(12.0, bodies[idx].radius) * 0.35, min: -10.0, max: 10.0, fallback: 0.0)
        sanitizeAllBodies()
    }

    /// Applies an accelerometer or button-triggered shake impulse and wakes the simulation.
    public mutating func applyShakeImpulse(ax: Double, ay: Double, strength: Double = 1.0) {
        guard !bodies.isEmpty else { return }
        let safeStrength = Self.clampFinite(strength, min: 0.1, max: 3.0, fallback: 1.0)
        let safeAx = Self.clampFinite(ax, min: -4.0, max: 4.0, fallback: 0.0)
        let safeAy = Self.clampFinite(ay, min: -4.0, max: 4.0, fallback: -1.0)

        wake()
        for i in bodies.indices {
            let h = Self.fnv1aHash(bodies[i].recordId)
            let jitterX = (Double(h & 0xff) / 255.0 - 0.5) * 180.0
            let jitterY = -Double((h >> 8) & 0xff) / 255.0 * 240.0
            bodies[i].vx = Self.clampFinite(
                bodies[i].vx + (safeAx * 240.0 + jitterX) * safeStrength,
                min: -900.0,
                max: 900.0,
                fallback: 0.0
            )
            bodies[i].vy = Self.clampFinite(
                bodies[i].vy + (min(-0.6, safeAy) * 280.0 + jitterY) * safeStrength,
                min: -980.0,
                max: 900.0,
                fallback: -240.0
            )
            bodies[i].omega = Self.clampFinite(
                bodies[i].omega + (jitterX / 40.0) * safeStrength,
                min: -10.0,
                max: 10.0,
                fallback: 0.0
            )
        }
    }

    // MARK: - Jar Geometry (Single Source of Truth)

    public var floorY: Double {
        max(32.0, boundsHeight - 14.0)
    }

    public var ceilingY: Double {
        min(floorY - 24.0, boundsHeight * 0.09)
    }

    /// Returns horizontal playable `[minX, maxX]` bounds for a pebble center of `radius` at vertical center `y`.
    public func interiorXBounds(atY y: Double, radius: Double) -> (minX: Double, maxX: Double) {
        let safeR = Self.clampFinite(radius, min: 4.0, max: max(4.0, boundsWidth * 0.45), fallback: 14.0)
        let wallPad = 12.0
        let t = Self.clampFinite((y - ceilingY) / max(1.0, floorY - ceilingY), min: 0.0, max: 1.0, fallback: 0.5)

        let insetFraction: Double
        switch jarShape {
        case .mason:
            if t < 0.14 {
                insetFraction = 0.16
            } else if t < 0.24 {
                let k = (t - 0.14) / 0.10
                insetFraction = 0.16 * (1.0 - k)
            } else if t > 0.90 {
                let k = (t - 0.90) / 0.10
                insetFraction = 0.05 * k
            } else {
                insetFraction = 0.0
            }
        case .flask:
            if t < 0.28 {
                insetFraction = 0.27
            } else if t < 0.62 {
                let k = (t - 0.28) / 0.34
                insetFraction = 0.27 * (1.0 - k)
            } else if t > 0.92 {
                let k = (t - 0.92) / 0.08
                insetFraction = 0.06 * k
            } else {
                insetFraction = 0.0
            }
        case .pill:
            let capsuleRadius = boundsWidth * 0.5
            let dyTop = capsuleRadius - max(0.0, y - ceilingY)
            let dyBottom = max(0.0, y - (floorY - capsuleRadius))
            let edge = max(dyTop, dyBottom)
            if edge > 0, edge < capsuleRadius {
                let chord = sqrt(max(0.0, capsuleRadius * capsuleRadius - edge * edge))
                let margin = max(0.0, capsuleRadius - chord)
                insetFraction = min(0.32, margin / max(1.0, boundsWidth))
            } else {
                insetFraction = 0.0
            }
        }

        let inset = boundsWidth * insetFraction + wallPad + safeR
        let minX = min(boundsWidth * 0.5, inset)
        let maxX = max(minX, boundsWidth - inset)
        return (minX, maxX)
    }

    // MARK: - Stepping

    /// Advances the simulation using a fixed `1/120s` timestep capped at 3 substeps per frame.
    /// Does zero work when `isSleeping == true`.
    public mutating func step(deltaTime: Double) {
        guard !isSleeping, !bodies.isEmpty else { return }
        let clampedDt = Self.clampFinite(deltaTime, min: 0.0, max: 0.05, fallback: Self.fixedDeltaTime)
        accumulator += clampedDt

        var substeps = 0
        while accumulator >= Self.fixedDeltaTime && substeps < Self.maxSubstepsPerFrame {
            integrateSingleSubstep(dt: Self.fixedDeltaTime)
            accumulator -= Self.fixedDeltaTime
            substeps += 1
        }
        // Prevent accumulator spiral-of-death after pauses/backgrounding.
        if accumulator > Self.fixedDeltaTime * Double(Self.maxSubstepsPerFrame) {
            accumulator = 0.0
        }
        if substeps > 0 {
            evaluateSleep(elapsed: Double(substeps) * Self.fixedDeltaTime)
        }
    }

    /// Deterministically runs physics to a resting static stack (used on macOS, Reduce Motion, and previews).
    public mutating func settleDeterministically(maxSteps: Int = maxPreSettleSteps) {
        guard !bodies.isEmpty else {
            isSleeping = true
            return
        }
        wake()
        let limit = max(1, min(1_200, maxSteps))
        for _ in 0..<limit {
            integrateSingleSubstep(dt: Self.fixedDeltaTime)
            evaluateSleep(elapsed: Self.fixedDeltaTime)
            if isSleeping {
                break
            }
        }
        // Final positional relaxation and strict zero-velocity rest state for 0% idle CPU.
        for _ in 0..<4 {
            resolvePairwiseRelaxation()
            for i in bodies.indices {
                clampBodyToJar(at: i)
            }
        }
        for i in bodies.indices {
            bodies[i].vx = 0.0
            bodies[i].vy = 0.0
            bodies[i].omega = 0.0
            bodies[i].resting = true
        }
        accumulator = 0.0
        calmDuration = Self.sleepHoldDuration
        isSleeping = true
    }

    private mutating func integrateSingleSubstep(dt: Double) {
        let prevX = bodies.map(\.x)
        let prevY = bodies.map(\.y)

        for i in bodies.indices {
            if bodies[i].recordId == grabbedRecordId {
                clampBodyToJar(at: i)
                continue
            }
            bodies[i].vy += Self.gravity * dt
            bodies[i].x += bodies[i].vx * dt
            bodies[i].y += bodies[i].vy * dt
            bodies[i].rotation += bodies[i].omega * dt
            bodies[i].vx *= 0.996
            bodies[i].vy *= 0.997
            bodies[i].omega *= Self.angularDamping
            clampBodyToJar(at: i)
        }

        for _ in 0..<Self.relaxationIterations {
            resolvePairwiseImpulses()
            resolvePairwiseRelaxation()
            for i in bodies.indices {
                clampBodyToJar(at: i)
            }
        }

        // Reconcile velocities against positional projection so stacked resting pebbles
        // shed gravity micro-jitter and converge cleanly to zero velocity (auto-sleep).
        let invDt = 1.0 / max(1e-6, dt)
        for i in bodies.indices {
            let effVx = (bodies[i].x - prevX[i]) * invDt
            let effVy = (bodies[i].y - prevY[i]) * invDt
            if bodies[i].vy > 0 && effVy < bodies[i].vy * 0.35 {
                bodies[i].vy = max(0.0, effVy)
                if bodies[i].vy < 14.0 {
                    bodies[i].vy = 0.0
                }
                bodies[i].vx *= 0.92
                bodies[i].omega *= 0.85
            }
            if abs(effVx) + abs(effVy) < Self.sleepSpeedThreshold * 2.5
                && abs(bodies[i].vx) + abs(bodies[i].vy) < 42.0 {
                bodies[i].vx *= 0.72
                bodies[i].vy *= 0.72
                bodies[i].omega *= 0.72
            }
        }

        sanitizeAllBodies()
    }

    private mutating func clampBodyToJar(at index: Int) {
        var body = bodies[index]
        let minY = ceilingY + body.radius
        let maxY = max(minY, floorY - body.radius)

        if body.y > maxY {
            body.y = maxY
            if body.vy > 0 {
                body.vy = -body.vy * Self.restitution
                if abs(body.vy) < 12.0 {
                    body.vy = 0.0
                }
            }
            body.vx *= Self.tangentialDamping
            body.omega = body.vx / max(8.0, body.radius) * 0.25
        } else if body.y < minY {
            body.y = minY
            if body.vy < 0 {
                body.vy = -body.vy * Self.restitution
            }
        }

        let xBounds = interiorXBounds(atY: body.y, radius: body.radius)
        if body.x < xBounds.minX {
            body.x = xBounds.minX
            if body.vx < 0 {
                body.vx = -body.vx * Self.restitution
                if abs(body.vx) < 8.0 {
                    body.vx = 0.0
                }
            }
            body.omega *= Self.tangentialDamping
        } else if body.x > xBounds.maxX {
            body.x = xBounds.maxX
            if body.vx > 0 {
                body.vx = -body.vx * Self.restitution
                if abs(body.vx) < 8.0 {
                    body.vx = 0.0
                }
            }
            body.omega *= Self.tangentialDamping
        }
        bodies[index] = body
    }

    private mutating func resolvePairwiseImpulses() {
        let count = bodies.count
        guard count > 1 else { return }

        for i in 0..<count {
            for j in (i + 1)..<count {
                let dx = bodies[j].x - bodies[i].x
                let dy = bodies[j].y - bodies[i].y
                let minDist = bodies[i].radius + bodies[j].radius
                let distSq = dx * dx + dy * dy
                guard distSq < minDist * minDist else { continue }

                let dist = sqrt(max(1e-8, distSq))
                let nx = distSq > 1e-8 ? dx / dist : 0.0
                let ny = distSq > 1e-8 ? dy / dist : 1.0

                let rvx = bodies[j].vx - bodies[i].vx
                let rvy = bodies[j].vy - bodies[i].vy
                let velAlongNormal = rvx * nx + rvy * ny
                guard velAlongNormal < 0 else { continue }

                let invMassI = 1.0 / max(1.0, bodies[i].radius * bodies[i].radius)
                let invMassJ = 1.0 / max(1.0, bodies[j].radius * bodies[j].radius)
                let invMassSum = invMassI + invMassJ
                let e = abs(velAlongNormal) < 28.0 ? 0.0 : Self.restitution
                let impulseMag = -(1.0 + e) * velAlongNormal / invMassSum

                let ix = impulseMag * nx
                let iy = impulseMag * ny
                bodies[i].vx -= ix * invMassI
                bodies[i].vy -= iy * invMassI
                bodies[j].vx += ix * invMassJ
                bodies[j].vy += iy * invMassJ

                // Apply subtle tangential friction damping to settle stacks calmly.
                let tx = -ny
                let ty = nx
                let vt = rvx * tx + rvy * ty
                let jt = -vt * (1.0 - Self.tangentialDamping) * 0.5 / invMassSum
                bodies[i].vx -= jt * tx * invMassI
                bodies[i].vy -= jt * ty * invMassI
                bodies[j].vx += jt * tx * invMassJ
                bodies[j].vy += jt * ty * invMassJ

                let spinDelta = vt * 0.0025
                bodies[i].omega -= spinDelta
                bodies[j].omega += spinDelta
            }
        }
    }

    private mutating func resolvePairwiseRelaxation() {
        let count = bodies.count
        guard count > 1 else { return }

        for i in 0..<count {
            for j in (i + 1)..<count {
                let dx = bodies[j].x - bodies[i].x
                let dy = bodies[j].y - bodies[i].y
                let minDist = bodies[i].radius + bodies[j].radius
                let distSq = dx * dx + dy * dy
                guard distSq < minDist * minDist else { continue }

                let dist = sqrt(max(1e-8, distSq))
                let nx = distSq > 1e-8 ? dx / dist : (i % 2 == 0 ? 1.0 : -1.0)
                let ny = distSq > 1e-8 ? dy / dist : 0.0
                let overlap = (minDist - dist) * 0.5

                bodies[i].x -= nx * overlap
                bodies[i].y -= ny * overlap
                bodies[j].x += nx * overlap
                bodies[j].y += ny * overlap
            }
        }
    }

    private mutating func evaluateSleep(elapsed: Double) {
        if grabbedRecordId != nil {
            calmDuration = 0.0
            isSleeping = false
            return
        }
        let allCalm = bodies.allSatisfy { abs($0.vx) + abs($0.vy) < Self.sleepSpeedThreshold }
        if allCalm {
            calmDuration += elapsed
            if calmDuration >= Self.sleepHoldDuration {
                for i in bodies.indices {
                    bodies[i].vx = 0.0
                    bodies[i].vy = 0.0
                    bodies[i].omega = 0.0
                    bodies[i].resting = true
                }
                isSleeping = true
                accumulator = 0.0
            }
        } else {
            calmDuration = 0.0
            for i in bodies.indices {
                bodies[i].resting = false
            }
        }
    }

    private mutating func sanitizeAllBodies() {
        for i in bodies.indices {
            if !bodies[i].x.isFinite { bodies[i].x = boundsWidth * 0.5 }
            if !bodies[i].y.isFinite { bodies[i].y = floorY * 0.5 }
            if !bodies[i].vx.isFinite { bodies[i].vx = 0.0 }
            if !bodies[i].vy.isFinite { bodies[i].vy = 0.0 }
            if !bodies[i].rotation.isFinite { bodies[i].rotation = 0.0 }
            if !bodies[i].omega.isFinite { bodies[i].omega = 0.0 }
        }
    }

    // MARK: - Hit Testing

    /// Returns the pebble nearest to `point` within its circle plus a touch margin.
    public func hitTest(point: CGPoint, touchMargin: Double = 6.0) -> PebbleBody? {
        guard point.x.isFinite, point.y.isFinite else { return nil }
        var best: PebbleBody?
        var bestDistSq = Double.infinity
        for body in bodies {
            let dx = Double(point.x) - body.x
            let dy = Double(point.y) - body.y
            let r = body.radius + max(0.0, touchMargin)
            let distSq = dx * dx + dy * dy
            if distSq <= r * r && distSq < bestDistSq {
                bestDistSq = distSq
                best = body
            }
        }
        return best
    }

    // MARK: - Numeric Guards

    private static func sanitizeDimension(_ value: Double, fallback: Double) -> Double {
        guard value.isFinite, value >= 80.0 else { return fallback }
        return min(2_000.0, value)
    }

    private static func clampFinite(_ value: Double, min: Double, max: Double, fallback: Double) -> Double {
        guard value.isFinite else { return fallback }
        return Swift.min(max, Swift.max(min, value))
    }
}
