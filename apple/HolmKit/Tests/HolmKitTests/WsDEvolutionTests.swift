import Foundation
import Testing
@testable import HolmKit

private actor MockLayoutEditingEngine: DirectLayoutEditingEngine {
    private(set) var receivedActions: [DirectLayoutTweakAction] = []
    private(set) var undoneRevIds: [String] = []
    var shouldFailMessage: String?

    func applyLayoutTweak(
        islandId: String,
        viewId: String,
        action: DirectLayoutTweakAction
    ) async throws -> DirectLayoutTweakOutcome {
        if let msg = shouldFailMessage {
            throw LayoutValidationMessage(text: msg)
        }
        receivedActions.append(action)
        return DirectLayoutTweakOutcome(
            newRevId: "rev_2",
            previousRevId: "rev_1",
            summaryZh: "切换为双列布局",
            summaryEn: "Switched to Two columns layout"
        )
    }

    func undoLayoutTweak(islandId: String, previousRevId: String) async throws {
        undoneRevIds.append(previousRevId)
    }
}

@Suite("WS-D Layout Editor & Theme Packs")
struct WsDEvolutionTests {
    @Test
    @MainActor
    func layoutEditorTogglePerformAndFiveSecondUndo() async {
        let state = DirectLayoutEditorState(initialLayout: .singleColumn)
        #expect(!state.isEditing)

        state.toggleEditing()
        #expect(state.isEditing)

        let engine = MockLayoutEditingEngine()
        let ok = await state.perform(
            .setPageLayout(.twoColumn),
            islandId: "test_island",
            viewId: "home",
            using: engine,
            isEnglish: false
        )
        #expect(ok)
        #expect(state.currentPageLayout == .twoColumn)
        #expect(state.activeUndoNotice?.durationMs == 5_000)
        #expect(state.activeUndoNotice?.actionLabel == "撤回")

        let undone = await state.performUndo(islandId: "test_island", using: engine)
        #expect(undone)
        #expect(state.activeUndoNotice == nil)
        #expect(await engine.undoneRevIds == ["rev_1"])
    }

    @Test
    @MainActor
    func layoutEditorGuardsTitleLengthAndLastBlock() {
        let state = DirectLayoutEditorState()
        let onlyBlock = DirectLayoutBlockInfo(
            id: "only_block",
            displayTitle: "支出列表",
            isTopLevelPageChild: true,
            canMoveUp: false,
            canMoveDown: false,
            isOnlyPageBlock: true
        )
        state.requestDelete(onlyBlock, isEnglish: false)
        #expect(state.pendingDeleteBlock == nil)
        #expect(state.errorMessage?.contains("至少需要保留一个") == true)

        switch DirectLayoutEditorState.validateTitle("   ", isEnglish: false) {
        case .success: Issue.record("blank title must fail")
        case let .failure(err): #expect(err.text.contains("不能为空"))
        }

        let tooLong = String(repeating: "测", count: 65)
        switch DirectLayoutEditorState.validateTitle(tooLong, isEnglish: false) {
        case .success: Issue.record("65-char title must fail")
        case let .failure(err): #expect(err.text.contains("64"))
        }
    }

    @Test
    func themePackPreviewContrastChecksAndErrorHumanization() {
        let validJson = """
        {
          "schema_version": "holm.theme-pack/v1",
          "pack_id": "kyoto_matcha",
          "name": "京都抹茶",
          "name_en": "Kyoto Matcha",
          "author": "Holm Community",
          "palette": {
            "light": {
              "bg_surface": "#F4F6F0",
              "bg_card": "#FFFFFF",
              "text_primary": "#1D261C",
              "text_secondary": "#4A5947",
              "accent": "#2E6A43",
              "accent_fg": "#FFFFFF"
            },
            "dark": {
              "bg_surface": "#121712",
              "bg_card": "#1A211A",
              "text_primary": "#ECF2EA",
              "text_secondary": "#A7B8A3",
              "accent": "#76C48D",
              "accent_fg": "#0F1B12"
            }
          }
        }
        """
        let valid = ThemePackPayloadPreview.decode(from: validJson)
        #expect(valid != nil)
        #expect(valid?.localContrastWarnings(isEnglish: false).isEmpty == true)

        let lowContrastJson = validJson.replacingOccurrences(of: "#1D261C", with: "#929292")
        let bad = ThemePackPayloadPreview.decode(from: lowContrastJson)
        let warnings = bad?.localContrastWarnings(isEnglish: false) ?? []
        #expect(!warnings.isEmpty)
        #expect(warnings.first?.contains("4.5:1") == true)

        let humanized = humanizeThemePackError(
            "invalid hex color for 'light.accent': 'url(<external-url>)' (expected #RRGGBB)",
            isEnglish: false
        )
        #expect(humanized.contains("#RRGGBB"))
        #expect(humanized.contains("外部链接"))

        let unknownHumanized = humanizeThemePackError(
            "invalid theme pack JSON: unknown field `custom_css`",
            isEnglish: false
        )
        #expect(unknownHumanized.contains("不支持的字段"))
    }
}
