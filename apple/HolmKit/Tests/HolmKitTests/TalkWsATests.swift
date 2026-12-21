import Foundation
import Testing
@testable import HolmKit

private actor PromptRecorder {
    var lastInstructions: String?
    var lastPrompt: String?

    func record(instructions: String, prompt: String) {
        lastInstructions = instructions
        lastPrompt = prompt
    }

    func getPrompt() -> String? { lastPrompt }
}

private struct CapturingPolishGenerator: OnDeviceTextGenerating {
    let recorder: PromptRecorder

    func currentStatus() -> OnDeviceLightAiStatus { .available }

    func generateJsonDraft(instructions: String, prompt: String) async throws -> String {
        await recorder.record(instructions: instructions, prompt: prompt)
        return "本月餐饮共 2 笔，合计 66 元。"
    }
}

@Suite("Talk WS-A Tests (TC-V050-01..08)")
struct TalkWsATests {
    @Test("Undo durations follow INV-9 (4.0s log, 5.0s layout)")
    func undoDurationsMatchContract() {
        #expect(QuickCaptureConstants.undoToastDuration == .seconds(4.0))
        #expect(QuickCaptureConstants.layoutUndoToastDuration == .seconds(5.0))
        #expect(QuickCaptureConstants.ambiguousIntentThreshold == 0.62)
    }

    @Test("Mode lock toggle and direct-write guards prevent accidental writes (TC-V050-03/04/07/08)")
    func guardsAndLockingWork() {
        #expect(TalkIntentGuards.toggledLock(current: nil, tapped: .ask) == .ask)
        #expect(TalkIntentGuards.toggledLock(current: .ask, tapped: .ask) == nil)
        #expect(TalkIntentGuards.toggledLock(current: .ask, tapped: .shape) == .shape)

        let logHigh = TalkIntentResult(mode: .log, confidence: .high, score: 0.9, reasonZh: "记", reasonEn: "Log", locked: false)
        #expect(!TalkIntentGuards.blocksDirectWrite(result: logHigh))
        #expect(!TalkIntentGuards.shouldShowAmbiguousChoices(result: logHigh))

        let askHigh = TalkIntentResult(mode: .ask, confidence: .high, score: 0.96, reasonZh: "问", reasonEn: "Ask", locked: false)
        #expect(TalkIntentGuards.blocksDirectWrite(result: askHigh))
        #expect(!TalkIntentGuards.shouldShowAmbiguousChoices(result: askHigh))

        let lockedAsk = TalkIntentResult(mode: .ask, confidence: .high, score: 1.0, reasonZh: "锁定问", reasonEn: "Locked Ask", locked: true)
        #expect(TalkIntentGuards.blocksDirectWrite(result: lockedAsk))
        #expect(!TalkIntentGuards.shouldShowAmbiguousChoices(result: lockedAsk))

        let shapeHigh = TalkIntentResult(mode: .shape, confidence: .high, score: 0.92, reasonZh: "塑", reasonEn: "Shape", locked: false)
        #expect(TalkIntentGuards.blocksDirectWrite(result: shapeHigh))

        let ambiguous = TalkIntentResult(mode: .ask, confidence: .ambiguous, score: 0.50, reasonZh: "歧义", reasonEn: "Ambiguous", locked: false)
        #expect(TalkIntentGuards.blocksDirectWrite(result: ambiguous))
        #expect(TalkIntentGuards.shouldShowAmbiguousChoices(result: ambiguous))
    }

    @Test("Polish answer strictly sends sanitized aggregate numbers without raw notes or IDs (TC-V050-05)")
    func polishPayloadStripsSensitiveData() async {
        let fakeAtt = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        let answer = LocalQaAnswer(
            headlineZh: "本月「餐饮」共 2 笔，合计 66 元",
            headlineEn: "This month for \"餐饮\": 66 元 total across 2 record(s)",
            primaryValue: 66.0,
            unit: "元",
            matchedCount: 2,
            timeWindowLabel: "本月",
            breakdown: [
                QaBreakdownItem(label: "餐饮", value: 66.0, count: 2),
                QaBreakdownItem(label: "att_\(fakeAtt)", value: 10.0, count: 1),
                QaBreakdownItem(label: "record_id=123", value: 5.0, count: 1),
            ],
            sourceQuerySummary: "合计 · 本月 · 餐饮"
        )

        let recorder = PromptRecorder()
        let generator = CapturingPolishGenerator(recorder: recorder)
        let provider = OnDeviceLightAiProvider(isEnabled: true, generator: generator)
        let polished = await provider.polishLocalQaAnswer(answer: answer, isEnglish: false)
        #expect(polished == "本月餐饮共 2 笔，合计 66 元。")

        let sent = await recorder.getPrompt() ?? ""
        #expect(sent.contains("66"))
        #expect(!sent.contains(fakeAtt))
        #expect(!sent.contains("_id"))
        #expect(!sent.contains("headline"))
    }

    @Test("Talk UI copy contains zero technical jargon")
    func talkCopyZeroJargon() {
        let forbidden = ["IR", "SQLite", "WAL", "HLC", "UniFFI", "_id", "Gate", "Fork", "ASMR", "Lightbox", "Ghost"]
        let samples = [
            TalkCopy.chipTitle(.log, isEnglish: false),
            TalkCopy.chipTitle(.ask, isEnglish: false),
            TalkCopy.chipTitle(.shape, isEnglish: false),
            TalkCopy.placeholder(lockedMode: nil, fieldHints: [], islandName: nil, isEnglish: false),
            TalkCopy.placeholder(lockedMode: nil, fieldHints: [], islandName: nil, isEnglish: true),
            TalkCopy.saveAsRecordChoice(isEnglish: false),
            TalkCopy.queryOnlyChoice(isEnglish: false),
            TalkCopy.polishAnswerButton(isEnglish: false),
            TalkCopy.localOnlyBadge(isEnglish: false),
            TalkCopy.instantPreviewBadge(isEnglish: false),
        ]
        for s in samples {
            for word in forbidden {
                #expect(!s.contains(word), "Forbidden term '\(word)' leaked in '\(s)'")
            }
        }
    }

    @Test("Stale LOG draft is rejected when input switches to a question")
    func staleLogDraftBlockedOnQuestion() {
        let askIntent = TalkIntentResult(
            mode: .ask,
            confidence: .high,
            score: 0.95,
            reasonZh: "检测为统计提问",
            reasonEn: "Detected as local question",
            locked: false
        )
        #expect(!TalkIntentGuards.canCommitLogDraft(
            draftRawInput: "咖啡 28",
            submittedText: "本月咖啡花了多少？",
            latestIntent: askIntent
        ))
        #expect(!TalkIntentGuards.canCommitLogDraft(
            draftRawInput: "咖啡 28",
            submittedText: "拿铁 32",
            latestIntent: nil
        ))
        let logIntent = TalkIntentResult(
            mode: .log,
            confidence: .high,
            score: 0.93,
            reasonZh: "记录",
            reasonEn: "Log",
            locked: false
        )
        #expect(TalkIntentGuards.canCommitLogDraft(
            draftRawInput: "咖啡 28",
            submittedText: "咖啡 28",
            latestIntent: logIntent
        ))
    }

    @Test("Classifier failure fallback fails closed and never permits direct write (P1-2)")
    func classifyFailureFallbackBlocksWrite() {
        let fallback = TalkIntentGuards.safeFallbackIntentOnError()
        #expect(fallback.mode != .log)
        #expect(fallback.confidence == .ambiguous)
        #expect(TalkIntentGuards.blocksDirectWrite(result: fallback))
        #expect(TalkIntentGuards.shouldShowAmbiguousChoices(result: fallback))
        #expect(!TalkIntentGuards.canCommitLogDraft(
            draftRawInput: "咖啡 28",
            submittedText: "咖啡 28",
            latestIntent: fallback
        ))
    }
}
