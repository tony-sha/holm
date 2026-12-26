import Foundation
import XCTest
@testable import HolmKit

final class TactileSensoryTests: XCTestCase {
    @MainActor
    func testSensoryEngineDefaultsSoundOffAndSupportsToggle() {
        let suiteName = "holm.sensory.test.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let engine = HolmSensoryEngine(defaults: defaults)
        XCTAssertFalse(engine.isSoundEnabled, "TC-V050-36: micro-sound must default strictly OFF")
        XCTAssertTrue(engine.isHapticsEnabled)

        XCTAssertTrue(engine.toggleSound())
        XCTAssertTrue(engine.isSoundEnabled)
        XCTAssertTrue(defaults.bool(forKey: HolmSensoryEngine.soundEnabledDefaultsKey))

        // Reloading preserves explicit user opt-in.
        let reloaded = HolmSensoryEngine(defaults: defaults)
        XCTAssertTrue(reloaded.isSoundEnabled)

        reloaded.setSoundEnabled(false)
        XCTAssertFalse(reloaded.isSoundEnabled)
    }

    func testSynthesizerGeneratesBoundedZeroAssetWaveforms() {
        for cue in HolmSensoryCue.allCases {
            let samples = HolmSensorySynthesizer.synthesizeSamples(for: cue)
            let expectedFrames = Int((cue.durationSeconds * HolmSensorySynthesizer.defaultSampleRate).rounded())
            XCTAssertEqual(samples.count, expectedFrames, "Duration mismatch for \(cue)")
            XCTAssertFalse(samples.isEmpty)
            for s in samples {
                XCTAssertTrue(s.isFinite, "Non-finite sample in \(cue)")
                XCTAssertGreaterThanOrEqual(s, -1.0)
                XCTAssertLessThanOrEqual(s, 1.0)
            }
            // Tail ends cleanly at zero to avoid click artifacts.
            XCTAssertEqual(samples.last ?? 1.0, 0.0, accuracy: 1e-4)
        }
    }

    func testTactileDialMathQuantizesClampsAndEliminatesFloatTails() {
        XCTAssertEqual(TactileDialMath.quantize(0.1 + 0.2, min: 0.0, max: 10.0, step: 0.1), 0.3)
        XCTAssertEqual(TactileDialMath.format(4.300000000000001, min: 0.0, max: 10.0, step: 0.1), "4.3")
        XCTAssertEqual(TactileDialMath.quantize(-12.0, min: 0.0, max: 10.0, step: 0.5), 0.0)
        XCTAssertEqual(TactileDialMath.quantize(42.0, min: 0.0, max: 10.0, step: 0.5), 10.0)
        XCTAssertEqual(TactileDialMath.quantize(.nan, min: 2.0, max: 8.0, step: 0.5), 2.0)
        XCTAssertEqual(TactileDialMath.format(-0.0, min: -5.0, max: 5.0, step: 1.0), "0")

        var v = 0.0
        for _ in 0..<86 {
            v = TactileDialMath.stepValue(from: v, deltaSteps: 1, min: 0.0, max: 10.0, step: 0.05)
        }
        XCTAssertEqual(v, 4.3)
        XCTAssertEqual(TactileDialMath.format(v, min: 0.0, max: 10.0, step: 0.05), "4.30")

        XCTAssertEqual(TactileDialMath.stepValue(from: 9.5, deltaSteps: 5, min: 0.0, max: 10.0, step: 0.5), 10.0)
        XCTAssertEqual(TactileDialMath.stepValue(from: 0.5, deltaSteps: -5, min: 0.0, max: 10.0, step: 0.5), 0.0)
        XCTAssertEqual(TactileDialMath.fraction(for: 5.0, min: 0.0, max: 10.0), 0.5, accuracy: 1e-9)
    }

    func testTactileDialPropsFallbackHumanizesBareFields() {
        let props = TactileDialProps(
            field: "daily_cups",
            stateKey: nil,
            label: "   ",
            value: 99,
            min: 0,
            max: 12,
            step: 1,
            unit: "杯"
        )
        XCTAssertEqual(props.value, 12)
        XCTAssertEqual(props.formattedValue, "12")
        XCTAssertEqual(props.resolvedLabel, "Daily Cups")
    }

    func testTactileDialStepLabelIsNotClampedToMin() {
        // Visual-P1-1 regression: min=2700, max=6500, step=100, unit="K" must show "100", never "2700".
        XCTAssertEqual(TactileDialMath.formatPlain(100.0), "100")
        XCTAssertEqual(TactileDialMath.formatPlain(0.5), "0.5")
        XCTAssertNotEqual(TactileDialMath.formatPlain(100.0), "2700")
    }

    @MainActor
    func testConfettiAndStampGridConstantsMatchDesignSpec() {
        let maxPieces = HolmConfettiBurstView.maxPieces
        let confettiDuration = HolmConfettiBurstView.durationSeconds
        let chargeDuration = HolmStampGridView.holdChargeDurationSeconds
        XCTAssertLessThanOrEqual(maxPieces, 28)
        XCTAssertEqual(confettiDuration, 1.2, accuracy: 1e-6)
        XCTAssertEqual(chargeDuration, 0.45, accuracy: 1e-6)
    }

    func testNumericInputValidatorRejectsInvalidTextAndEmptyRequiredAmounts() {
        let badZh = HolmNumericInputValidator.validate(
            rawText: "abc",
            isInteger: false,
            required: true,
            fieldName: "amount",
            isEnglish: false
        )
        XCTAssertNotNil(badZh)
        XCTAssertTrue(badZh?.contains("28.5") == true)

        let badEn = HolmNumericInputValidator.validate(
            rawText: "abc",
            isInteger: false,
            required: true,
            fieldName: "amount",
            isEnglish: true
        )
        XCTAssertNotNil(badEn)
        XCTAssertTrue(badEn?.contains("28.5") == true)

        let emptyRequired = HolmNumericInputValidator.validate(
            rawText: "   ",
            isInteger: false,
            required: true,
            fieldName: "amount",
            isEnglish: false
        )
        XCTAssertNotNil(emptyRequired)

        let zeroAmount = HolmNumericInputValidator.validate(
            rawText: "0",
            isInteger: false,
            required: true,
            fieldName: "amount",
            isEnglish: false
        )
        XCTAssertNotNil(zeroAmount)

        XCTAssertNil(
            HolmNumericInputValidator.validate(
                rawText: "28.50",
                isInteger: false,
                required: true,
                fieldName: "amount",
                isEnglish: false
            )
        )
        XCTAssertNil(
            HolmNumericInputValidator.validate(
                rawText: "",
                isInteger: true,
                required: false,
                fieldName: "duration",
                isEnglish: false
            )
        )
    }

    func testPebbleHabitColorIndexIsDeterministicPerHabit() {
        let a = PebblePhysicsEngine.habitColorIndex(for: "力量训练", paletteCount: 6)
        let b = PebblePhysicsEngine.habitColorIndex(for: " 力量训练 ", paletteCount: 6)
        XCTAssertEqual(a, b)
        XCTAssertGreaterThanOrEqual(a, 0)
        XCTAssertLessThan(a, 6)
    }
}
