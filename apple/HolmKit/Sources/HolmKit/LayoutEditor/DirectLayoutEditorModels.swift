import Foundation
import Observation

/// Shared constants for 0-second deterministic layout editing on Apple (INV-9).
public enum DirectLayoutEditorConstants {
    /// Unified undo toast duration for layout tweaks (5.0 seconds).
    public static let undoDuration: Duration = .seconds(5.0)
    public static let undoDurationMillis: UInt64 = 5_000
    public static let maxBlockTitleChars: Int = 64
    public static let supportedGridColumnCounts: [Int] = [2, 3, 4]
}

/// Page-level desktop layout options exposed by the lightweight layout editor.
public enum LayoutPageMode: String, CaseIterable, Sendable, Equatable, Hashable, Identifiable {
    case singleColumn = "single_column"
    case twoColumn = "two_column"
    case split = "split"

    public var id: String { rawValue }

    public func label(isEnglish: Bool) -> String {
        switch self {
        case .singleColumn: return isEnglish ? "Single column" : "单列"
        case .twoColumn: return isEnglish ? "Two columns" : "双列"
        case .split: return isEnglish ? "Split view" : "分栏"
        }
    }
}

/// Top-level column placement choices for direct children of a Page.
public enum LayoutColumnPlacement: String, CaseIterable, Sendable, Equatable, Hashable, Identifiable {
    case left
    case right
    case full

    public var id: String { rawValue }

    public func label(isEnglish: Bool) -> String {
        switch self {
        case .left: return isEnglish ? "Left" : "左栏"
        case .right: return isEnglish ? "Right" : "右栏"
        case .full: return isEnglish ? "Full width" : "通栏"
        }
    }
}

/// Supported chart presentation forms for 0-second switching.
public enum LayoutChartKind: String, CaseIterable, Sendable, Equatable, Hashable, Identifiable {
    case bar
    case horizontalBar = "horizontal_bar"
    case line
    case area
    case pie

    public var id: String { rawValue }

    public func label(isEnglish: Bool) -> String {
        switch self {
        case .bar: return isEnglish ? "Bar" : "柱状图"
        case .horizontalBar: return isEnglish ? "Horizontal bar" : "条形图"
        case .line: return isEnglish ? "Line" : "折线图"
        case .area: return isEnglish ? "Area" : "面积图"
        case .pie: return isEnglish ? "Pie" : "饼图"
        }
    }
}

/// Deterministic 0-second layout adjustment request (zero LLM calls).
public enum DirectLayoutTweakAction: Sendable, Equatable {
    case moveUp(nodeId: String)
    case moveDown(nodeId: String)
    case setPageLayout(LayoutPageMode)
    case setNodeColumn(nodeId: String, column: LayoutColumnPlacement)
    case renameNode(nodeId: String, newTitle: String)
    case removeNode(nodeId: String)
    case setGridColumns(nodeId: String, columns: Int)
    case setChartType(nodeId: String, chartType: LayoutChartKind)
}

/// Outcome returned by the engine after committing a layout tweak revision.
public struct DirectLayoutTweakOutcome: Sendable, Equatable {
    public let newRevId: String
    public let previousRevId: String
    public let summaryZh: String
    public let summaryEn: String
    public let undoDurationMs: UInt64

    public init(
        newRevId: String,
        previousRevId: String,
        summaryZh: String,
        summaryEn: String,
        undoDurationMs: UInt64 = DirectLayoutEditorConstants.undoDurationMillis
    ) {
        self.newRevId = newRevId
        self.previousRevId = previousRevId
        self.summaryZh = summaryZh
        self.summaryEn = summaryEn
        self.undoDurationMs = undoDurationMs
    }

    public func localizedSummary(isEnglish: Bool) -> String {
        isEnglish ? summaryEn : summaryZh
    }
}

/// Metadata describing one editable content block in the lightweight layout editor.
public struct DirectLayoutBlockInfo: Sendable, Equatable, Identifiable {
    public let id: String
    public let displayTitle: String
    public let isTopLevelPageChild: Bool
    public let canMoveUp: Bool
    public let canMoveDown: Bool
    public let isOnlyPageBlock: Bool
    public let supportsRename: Bool
    public let supportsGridColumns: Bool
    public let currentGridColumns: Int?
    public let supportsChartType: Bool
    public let currentChartType: LayoutChartKind?
    public let currentColumn: LayoutColumnPlacement?

    public init(
        id: String,
        displayTitle: String,
        isTopLevelPageChild: Bool,
        canMoveUp: Bool,
        canMoveDown: Bool,
        isOnlyPageBlock: Bool,
        supportsRename: Bool = true,
        supportsGridColumns: Bool = false,
        currentGridColumns: Int? = nil,
        supportsChartType: Bool = false,
        currentChartType: LayoutChartKind? = nil,
        currentColumn: LayoutColumnPlacement? = nil
    ) {
        self.id = id
        self.displayTitle = displayTitle
        self.isTopLevelPageChild = isTopLevelPageChild
        self.canMoveUp = canMoveUp
        self.canMoveDown = canMoveDown
        self.isOnlyPageBlock = isOnlyPageBlock
        self.supportsRename = supportsRename
        self.supportsGridColumns = supportsGridColumns
        self.currentGridColumns = currentGridColumns
        self.supportsChartType = supportsChartType
        self.currentChartType = currentChartType
        self.currentColumn = currentColumn
    }
}

/// Undo prompt emitted after a committed 0-second layout adjustment.
public struct DirectLayoutUndoNotice: Sendable, Equatable, Identifiable {
    public let id: UUID
    public let message: String
    public let actionLabel: String
    public let previousRevId: String
    public let durationMs: UInt64

    public init(
        id: UUID = UUID(),
        message: String,
        actionLabel: String,
        previousRevId: String,
        durationMs: UInt64 = DirectLayoutEditorConstants.undoDurationMillis
    ) {
        self.id = id
        self.message = message
        self.actionLabel = actionLabel
        self.previousRevId = previousRevId
        self.durationMs = durationMs
    }
}

/// Protocol seam decoupling `DirectLayoutEditor` from UniFFI bindings until Stage 2 wiring.
public protocol DirectLayoutEditingEngine: Sendable {
    func applyLayoutTweak(
        islandId: String,
        viewId: String,
        action: DirectLayoutTweakAction
    ) async throws -> DirectLayoutTweakOutcome

    func undoLayoutTweak(
        islandId: String,
        previousRevId: String
    ) async throws
}

/// Observable state backing the lightweight "调整布局" mode (0 visual noise when inactive).
@Observable
@MainActor
public final class DirectLayoutEditorState {
    public var isEditing: Bool = false
    public var currentPageLayout: LayoutPageMode
    public var pendingRenameBlock: DirectLayoutBlockInfo?
    public var renameDraft: String = ""
    public var pendingDeleteBlock: DirectLayoutBlockInfo?
    public var isApplying: Bool = false
    public var errorMessage: String?
    public var activeUndoNotice: DirectLayoutUndoNotice?

    public init(initialLayout: LayoutPageMode = .singleColumn) {
        self.currentPageLayout = initialLayout
    }

    public func toggleEditing() {
        isEditing.toggle()
        if !isEditing {
            clearTransientPrompts()
        }
    }

    public func clearTransientPrompts() {
        pendingRenameBlock = nil
        renameDraft = ""
        pendingDeleteBlock = nil
        errorMessage = nil
    }

    public func beginRename(_ block: DirectLayoutBlockInfo) {
        pendingRenameBlock = block
        renameDraft = block.displayTitle
        errorMessage = nil
    }

    public func requestDelete(_ block: DirectLayoutBlockInfo, isEnglish: Bool) {
        if block.isOnlyPageBlock {
            errorMessage = isEnglish
                ? "Keep at least one block on this page."
                : "页面至少需要保留一个内容区块，无法删除最后一个区块"
            return
        }
        pendingDeleteBlock = block
        errorMessage = nil
    }

    /// Validates a user-entered block title before sending it to Rust.
    public static func validateTitle(_ raw: String, isEnglish: Bool) -> Result<String, LayoutValidationMessage> {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            return .failure(
                LayoutValidationMessage(
                    text: isEnglish ? "Title cannot be empty." : "标题不能为空"
                )
            )
        }
        if trimmed.count > DirectLayoutEditorConstants.maxBlockTitleChars {
            return .failure(
                LayoutValidationMessage(
                    text: isEnglish
                        ? "Title must be \(DirectLayoutEditorConstants.maxBlockTitleChars) characters or fewer."
                        : "标题长度不能超过 \(DirectLayoutEditorConstants.maxBlockTitleChars) 个字符"
                )
            )
        }
        return .success(trimmed)
    }

    /// Executes a deterministic tweak through `engine` and surfaces a 5.0s undo notice on success.
    @discardableResult
    public func perform(
        _ action: DirectLayoutTweakAction,
        islandId: String,
        viewId: String,
        using engine: DirectLayoutEditingEngine,
        isEnglish: Bool = HolmKitL10n.isEnglish()
    ) async -> Bool {
        guard !isApplying else { return false }
        isApplying = true
        errorMessage = nil
        defer { isApplying = false }

        do {
            let outcome = try await engine.applyLayoutTweak(
                islandId: islandId,
                viewId: viewId,
                action: action
            )
            if case let .setPageLayout(layout) = action {
                currentPageLayout = layout
            }
            activeUndoNotice = DirectLayoutUndoNotice(
                message: outcome.localizedSummary(isEnglish: isEnglish),
                actionLabel: isEnglish ? "Undo" : "撤回",
                previousRevId: outcome.previousRevId,
                durationMs: outcome.undoDurationMs
            )
            return true
        } catch {
            errorMessage = error.localizedDescription
            return false
        }
    }

    @discardableResult
    public func performUndo(
        islandId: String,
        using engine: DirectLayoutEditingEngine
    ) async -> Bool {
        guard let notice = activeUndoNotice, !isApplying else { return false }
        isApplying = true
        errorMessage = nil
        defer { isApplying = false }

        do {
            try await engine.undoLayoutTweak(
                islandId: islandId,
                previousRevId: notice.previousRevId
            )
            activeUndoNotice = nil
            return true
        } catch {
            errorMessage = error.localizedDescription
            return false
        }
    }
}

public struct LayoutValidationMessage: Error, Sendable, Equatable {
    public let text: String
    public init(text: String) {
        self.text = text
    }
}
