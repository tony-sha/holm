import XCTest

@MainActor
final class HolmUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.textFields.firstMatch.waitForExistence(timeout: 15), "talk bar text field should exist")
        return app
    }

    private func waitKeyboard(_ app: XCUIApplication, exists: Bool, timeout: TimeInterval = 4) {
        let kb = app.keyboards.firstMatch
        let pred = NSPredicate(format: "exists == %@", NSNumber(value: exists))
        let exp = expectation(for: pred, evaluatedWith: kb)
        wait(for: [exp], timeout: timeout)
    }

    /// Stronger than `keyboards.exists`: the on-screen keyboard must have a real laid-out
    /// height (>150pt). This fails loudly when the simulator has a hardware keyboard and no
    /// software keyboard is actually shown, so a "dismissed" assertion cannot pass vacuously.
    @discardableResult
    private func waitForSoftKeyboard(_ app: XCUIApplication, shown: Bool, timeout: TimeInterval = 8) -> Bool {
        let kb = app.keyboards.firstMatch
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            // Read `exists` first: accessing `.frame` on a keyboard query with zero
            // matches raises a snapshot failure instead of returning a zero rect.
            if kb.exists {
                let height = kb.frame.height
                if shown {
                    if height > 150 { return true }
                } else if height <= 1 {
                    return true
                }
            } else if !shown {
                return true
            }
            RunLoop.current.run(until: Date().addingTimeInterval(0.15))
        }
        if !kb.exists { return !shown }
        let height = kb.frame.height
        return shown ? height > 150 : height <= 1
    }

    private func visibleTextField(_ app: XCUIApplication) -> XCUIElement {
        let fields = app.textFields
        for index in 0..<fields.count {
            let candidate = fields.element(boundBy: index)
            if candidate.isHittable { return candidate }
        }
        return fields.firstMatch
    }

    /// Polls `isEnabled` because SwiftUI state updates can land a runloop after a tap.
    @discardableResult
    private func waitUntilEnabled(_ element: XCUIElement, timeout: TimeInterval = 3) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if element.exists, element.isEnabled { return true }
            RunLoop.current.run(until: Date().addingTimeInterval(0.15))
        }
        return element.exists && element.isEnabled
    }

    /// Taps a stable, non-control card body (the island intro paragraph). This exercises the
    /// outside-tap recognizer on a real ordinary card instead of a device-dependent coordinate.
    private func tapNormalCardBody(_ app: XCUIApplication) {
        let intro = app.staticTexts.matching(
            NSPredicate(format: "label CONTAINS %@", "真正拍板与承担后果")
        ).firstMatch
        if intro.waitForExistence(timeout: 5), intro.isHittable {
            intro.tap()
        } else {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.28)).tap()
        }
    }

    private func switchIsland(_ app: XCUIApplication, to name: String) {
        let switcher = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "换岛：")).firstMatch
        XCTAssertTrue(switcher.waitForExistence(timeout: 10))
        switcher.tap()
        let option = app.buttons[name]
        XCTAssertTrue(option.waitForExistence(timeout: 5), "island option \(name) should exist")
        option.tap()
        sleep(2)
    }

    private func fieldValue(_ tf: XCUIElement) -> String {
        (tf.value as? String) ?? ""
    }

    private func attachScreenshot(_ name: String) {
        let shot = XCUIScreen.main.screenshot()
        let attachment = XCTAttachment(screenshot: shot)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    // MARK: - A9

    func testA9KeyboardAndButtons() throws {
        let app = launch()
        let tf = app.textFields.firstMatch
        XCTAssertFalse(app.keyboards.firstMatch.exists)

        // First tap on the input must focus it and bring up the keyboard.
        tf.tap()
        XCTAssertTrue(waitForSoftKeyboard(app, shown: true), "a real software keyboard should be visible after focusing the talk field")
        tf.typeText("draft-a9-keep")
        XCTAssertEqual(fieldValue(tf), "draft-a9-keep")
        attachScreenshot("a9-01-keyboard-open-draft-typed")

        // First tap on an ordinary card body dismisses the keyboard; draft is preserved.
        tapNormalCardBody(app)
        XCTAssertTrue(waitForSoftKeyboard(app, shown: false), "tapping a normal card should dismiss the keyboard")
        XCTAssertFalse(app.keyboards.firstMatch.exists, "keyboard element should be gone after card tap")
        XCTAssertEqual(fieldValue(tf), "draft-a9-keep", "draft must survive card tap")
        attachScreenshot("a9-02-after-card-tap-keyboard-dismissed-draft-kept")

        // Tapping the field again must refocus and allow further input.
        // Tap near the trailing edge of the editable region so the insertion point
        // lands at the end of the existing draft. A center tap can land mid-text on
        // the compact 393pt width (iPhone 15 Pro); the wider 17 Pro puts it past the end.
        tf.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        XCTAssertTrue(waitForSoftKeyboard(app, shown: true), "tapping the field again should bring the keyboard back")
        tf.typeText("-2")
        XCTAssertEqual(fieldValue(tf), "draft-a9-keep-2")

        // A plain blank-region tap also dismisses (coordinate kept for the menu-dismiss path).
        let blank = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
        blank.tap()
        XCTAssertTrue(waitForSoftKeyboard(app, shown: false), "blank tap should dismiss the keyboard")
        XCTAssertEqual(fieldValue(tf), "draft-a9-keep-2", "draft must survive blank tap")

        // Refocus, then scroll: keyboard dismisses, draft preserved.
        tf.tap()
        XCTAssertTrue(waitForSoftKeyboard(app, shown: true), "keyboard should return before the scroll check")
        let labelBefore = app.staticTexts["累计记录"].frame
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.15))
        start.press(forDuration: 0.05, thenDragTo: end)
        sleep(1)
        let labelAfterUp = app.staticTexts["累计记录"].frame
        XCTAssertNotEqual(labelBefore, labelAfterUp, "scroll drag should move island content")
        XCTAssertTrue(waitForSoftKeyboard(app, shown: false), "scrolling should dismiss keyboard")
        XCTAssertEqual(fieldValue(tf), "draft-a9-keep-2", "draft must survive scroll dismiss")
        attachScreenshot("a9-03-after-scroll-keyboard-dismissed-draft-kept")

        // Button first hit while keyboard is up: top bar More opens menu on first tap.
        tf.tap()
        XCTAssertTrue(waitForSoftKeyboard(app, shown: true), "keyboard should be up for the first-tap button check")
        let more = app.buttons["更多"]
        XCTAssertTrue(more.exists)
        more.tap()
        sleep(1)
        let appearanceItem = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "外观主题")).firstMatch
        XCTAssertTrue(appearanceItem.waitForExistence(timeout: 3), "More menu should open on first button hit while keyboard is visible")
        attachScreenshot("a9-04-more-menu-opened-first-tap")
        // Close the menu without selecting anything.
        blank.tap()
        sleep(1)
        XCTAssertEqual(fieldValue(tf), "draft-a9-keep-2", "menu dismissal must not alter draft")
    }

    // MARK: - A7

    func testA7Gestures() throws {
        let app = launch()
        switchIsland(app, to: "小型规则试行")

        let target = app.buttons["给 2026-12-22 盖章"]
        XCTAssertTrue(target.waitForExistence(timeout: 8), "unstamped cell should exist")
        target.press(forDuration: 0.8)
        let stamped = app.buttons["2026-12-22 已盖章"]
        XCTAssertTrue(stamped.waitForExistence(timeout: 4), "long press should stamp the cell")
        sleep(1)
        let progress = app.staticTexts.matching(NSPredicate(format: "label == '1 / 14' OR label == '1/14'")).firstMatch
        XCTAssertTrue(progress.exists, "progress should be exactly 1/14 after one long press")
        XCTAssertEqual(app.buttons.matching(NSPredicate(format: "label ENDSWITH %@", "已盖章")).count, 1, "only one cell should be stamped")
        attachScreenshot("a7-01-longpress-stamped-exactly-once")

        // The seed's on_stamp action auto-opens the "新增试行打卡" create sheet.
        // Close it so the stamp wall is interactive again for the remaining checks.
        let sheetCancel = app.buttons["取消"]
        if sheetCancel.waitForExistence(timeout: 3) {
            sheetCancel.tap()
            sleep(1)
        }
        XCTAssertFalse(app.buttons["取消"].exists, "create sheet should be dismissed")

        // Move finger out before hold completes: cancels without writing.
        let cancelCell = app.buttons["给 2026-12-21 盖章"]
        XCTAssertTrue(cancelCell.waitForExistence(timeout: 5))
        let from = cancelCell.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let outside = app.staticTexts["14 天试行进度"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        from.press(forDuration: 0.1, thenDragTo: outside)
        sleep(1)
        XCTAssertTrue(app.buttons["给 2026-12-21 盖章"].exists, "moving finger out must cancel stamp")
        XCTAssertEqual(app.buttons.matching(NSPredicate(format: "label ENDSWITH %@", "已盖章")).count, 1, "cancelled stamp must not write")
        XCTAssertTrue(progress.exists, "progress should stay 1/14 after cancelled stamp")
        attachScreenshot("a7-02-move-out-cancelled-no-write")

        // Title long-press invokes edit.
        let title = app.staticTexts["试行印章墙"]
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        title.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 1.2)
        sleep(1)
        let editItem = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "AI 修改此模块")).firstMatch
        let editButton = app.buttons.matching(NSPredicate(format: "label == %@", "AI 修改")).firstMatch
        if editItem.waitForExistence(timeout: 2) {
            editItem.tap()
        } else {
            XCTAssertTrue(editButton.waitForExistence(timeout: 2), "title edit entry should be reachable")
            editButton.tap()
        }
        sleep(2)
        attachScreenshot("a7-03-title-longpress-edit-invoked")

        // Dismiss whatever editor opened, then test compare slider on decision journal.
        let close = app.buttons.matching(NSPredicate(format: "label IN %@", ["取消", "关闭", "完成", "Cancel", "Close"])).firstMatch
        if close.exists { close.tap() } else { app.swipeDown() }
        sleep(1)
        switchIsland(app, to: "选择日志")

        let slider = app.otherElements.matching(NSPredicate(format: "label == %@ AND value != nil", "当时 vs 现在")).firstMatch
        XCTAssertTrue(slider.waitForExistence(timeout: 8), "compare slider should exist")
        let initial = fieldValue(slider)
        let p1 = slider.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2))
        let p2 = slider.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.2))
        p1.press(forDuration: 0.05, thenDragTo: p2)
        sleep(1)
        let moved = fieldValue(slider)
        XCTAssertNotEqual(moved, initial, "dragging compare slider should change split ratio")
        attachScreenshot("a7-04-compare-slider-drag-changed-value")
    }

    // MARK: - A8

    private func openThemeStudio(_ app: XCUIApplication) {
        let more = app.buttons["更多"]
        XCTAssertTrue(more.waitForExistence(timeout: 5))
        more.tap()
        let appearanceItem = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "外观主题")).firstMatch
        XCTAssertTrue(appearanceItem.waitForExistence(timeout: 4), "Appearance item should exist in More menu")
        appearanceItem.tap()
        XCTAssertTrue(app.staticTexts["外观微调"].waitForExistence(timeout: 5), "Theme Studio should open")
    }

    func testA8CustomThemeSaveReopenAndPreset() throws {
        let app = launch()
        switchIsland(app, to: "选择日志")

        let tf = app.textFields.firstMatch
        tf.tap()
        waitKeyboard(app, exists: true, timeout: 5)
        tf.typeText("apply custom theme now")
        let send = app.buttons["发送"]
        XCTAssertTrue(send.isEnabled)
        send.tap()

        XCTAssertTrue(app.staticTexts["实时预览已就绪"].waitForExistence(timeout: 15), "agent preview should be ready")
        XCTAssertTrue(app.staticTexts["应用定制主题「暮光珊瑚」"].waitForExistence(timeout: 5))
        let applyButtons = app.buttons.matching(NSPredicate(format: "label == %@", "应用"))
        XCTAssertGreaterThanOrEqual(applyButtons.count, 1)
        let apply = applyButtons.element(boundBy: 0)
        XCTAssertTrue(apply.isHittable)
        apply.tap()
        XCTAssertTrue(app.staticTexts["已应用新调整。"].waitForExistence(timeout: 8), "agent preview apply should succeed")
        attachScreenshot("a8-01-custom-theme-applied-by-agent")
        let closeSheet = app.buttons.matching(NSPredicate(format: "label == %@", "关闭")).firstMatch
        if closeSheet.exists {
            closeSheet.tap()
        }
        sleep(2)

        openThemeStudio(app)
        XCTAssertTrue(app.staticTexts["AI 定制主题"].waitForExistence(timeout: 5), "custom badge should show after apply")
        XCTAssertTrue(app.staticTexts["暮光珊瑚"].exists, "custom theme name should show")
        XCTAssertTrue(app.buttons["切回预设"].exists, "switch-to-preset button should show")
        attachScreenshot("a8-02-theme-studio-shows-custom-theme")

        let save = app.buttons["保存"]
        XCTAssertTrue(save.waitForExistence(timeout: 3))
        // Density is persisted across runs. Tapping the already-selected segment is a no-op
        // (the store stays clean and Save remains disabled), so tap 紧凑 first; if the
        // persisted value was already compact, that leaves Save disabled and we toggle 舒展.
        let compact = app.buttons["紧凑"]
        let comfortable = app.buttons["舒展"]
        XCTAssertTrue(compact.waitForExistence(timeout: 3), "density compact option should exist")
        XCTAssertTrue(comfortable.waitForExistence(timeout: 3), "density comfortable option should exist")
        compact.tap()
        if !waitUntilEnabled(save, timeout: 2) {
            comfortable.tap()
        }
        XCTAssertTrue(waitUntilEnabled(save, timeout: 3), "save should be enabled after changing density")
        save.tap()
        sleep(3)

        app.terminate()
        let relaunched = launch()
        openThemeStudio(relaunched)
        XCTAssertTrue(relaunched.staticTexts["AI 定制主题"].waitForExistence(timeout: 5), "custom badge should persist after relaunch")
        XCTAssertTrue(relaunched.staticTexts["暮光珊瑚"].exists, "custom theme name should persist after relaunch")
        XCTAssertTrue(relaunched.buttons["切回预设"].exists)
        attachScreenshot("a8-03-custom-theme-persisted-after-relaunch")

        relaunched.buttons["切回预设"].tap()
        sleep(1)
        XCTAssertFalse(relaunched.staticTexts["AI 定制主题"].exists, "custom badge should disappear after switching to preset")
        let savePreset = relaunched.buttons["保存"]
        XCTAssertTrue(savePreset.waitForExistence(timeout: 3))
        XCTAssertTrue(waitUntilEnabled(savePreset, timeout: 3), "save should be enabled after switching back to preset")
        savePreset.tap()
        sleep(3)

        relaunched.terminate()
        let finalApp = launch()
        openThemeStudio(finalApp)
        XCTAssertFalse(finalApp.staticTexts["AI 定制主题"].exists, "preset should persist after relaunch")
        XCTAssertFalse(finalApp.buttons["切回预设"].exists, "preset should not show custom badge controls")
        attachScreenshot("a8-04-preset-restored-after-switch-and-relaunch")
        let cancel = finalApp.buttons["取消"]
        if cancel.exists { cancel.tap() }
    }

    // MARK: - Island switch compact-layout regression (iPhone 15 Pro, 393x852)

    /// The principal island-switch capsule. Its accessibility label is the localized
    /// "换岛：<island name>" and it is the only entry that always carries the current name.
    private func islandSwitcher(_ app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "换岛：")).firstMatch
    }

    /// Opens the island-list sheet from the principal capsule and waits for its Done control.
    @discardableResult
    private func openIslandSwitcher(_ app: XCUIApplication) -> Bool {
        let switcher = islandSwitcher(app)
        guard switcher.waitForExistence(timeout: 10), switcher.isHittable else { return false }
        switcher.tap()
        return app.buttons["完成"].waitForExistence(timeout: 6)
    }

    /// Scrolls the island-list sheet until the named row is realized, then returns it.
    private func scrollToIslandRow(_ app: XCUIApplication, name: String, maxSwipes: Int = 8) -> XCUIElement? {
        let exact = app.buttons[name]
        if exact.waitForExistence(timeout: 2), exact.exists { return exact }
        let predicate = NSPredicate(format: "label == %@ OR label BEGINSWITH %@", name, name)
        let fuzzy = app.buttons.matching(predicate).firstMatch
        for _ in 0..<maxSwipes {
            // Swipe up inside the presented sheet list.
            let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.72))
            let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.30))
            start.press(forDuration: 0.05, thenDragTo: end)
            Thread.sleep(forTimeInterval: 0.6)
            if fuzzy.exists { return fuzzy }
            if exact.exists { return exact }
        }
        return fuzzy.exists ? fuzzy : (exact.exists ? exact : nil)
    }

    private func selectIslandInSheet(_ app: XCUIApplication, name: String) {
        guard let row = scrollToIslandRow(app, name: name) else {
            XCTFail("island row \(name) should be present in the switcher sheet")
            return
        }
        row.tap()
        Thread.sleep(forTimeInterval: 1.5)
    }

    /// The header month subtitle (the income card repeats the same value).
    private func monthLabel(_ app: XCUIApplication) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label MATCHES %@", "^[0-9]{4}-[0-9]{2}$")).firstMatch
    }

    private func shiftedMonth(_ value: String, by delta: Int) -> String? {
        let parts = value.split(separator: "-")
        guard parts.count == 2, let year = Int(parts[0]), let month = Int(parts[1]) else { return nil }
        let index = year * 12 + (month - 1) + delta
        return String(format: "%04d-%02d", index / 12, index % 12 + 1)
    }

    /// End-to-end regression for the intermittent island-selection failure on a 393pt-wide
    /// phone. The ledger is the densest toolbar island: without the layout adaptation iOS 26
    /// drops the principal switch capsule and the More menu had no switch entry.
    func testIslandSwitchCompactLedgerRoundTrip() throws {
        let app = launch()
        Thread.sleep(forTimeInterval: 1.5)

        // Navigate to the dense ledger island (9th seed; its row is lazy and needs scrolling).
        XCTAssertTrue(openIslandSwitcher(app), "principal switcher should open the island sheet")
        selectIslandInSheet(app, name: "极简日常记账")
        let ledgerSpend = app.staticTexts["本月支出"]
        XCTAssertTrue(ledgerSpend.waitForExistence(timeout: 10), "ledger content should render")
        Thread.sleep(forTimeInterval: 1)

        // Core regression: the switch capsule must exist, be hittable, and carry the exact name.
        let ledgerSwitcher = islandSwitcher(app)
        XCTAssertTrue(ledgerSwitcher.waitForExistence(timeout: 5), "ledger switcher capsule should exist")
        XCTAssertTrue(ledgerSwitcher.isHittable, "ledger switcher capsule should be hittable")
        XCTAssertEqual(ledgerSwitcher.label, "换岛：极简日常记账")
        attachScreenshot("rt-01-ledger-switcher-restored")

        // The chevrons are previous/next MONTH actions, not island navigation. They now sit
        // beside the month subtitle and must still advance/restore the month.
        let monthBefore = monthLabel(app)
        XCTAssertTrue(monthBefore.waitForExistence(timeout: 5), "month subtitle should exist")
        let startMonth = monthBefore.label
        let expectedNext = shiftedMonth(startMonth, by: 1)
        let nextMonth = app.buttons["下个月"]
        let prevMonth = app.buttons["上个月"]
        XCTAssertTrue(nextMonth.waitForExistence(timeout: 5), "next-month action should be available")
        XCTAssertTrue(prevMonth.exists, "prev-month action should be available")
        XCTAssertTrue(nextMonth.isHittable && prevMonth.isHittable, "month pager buttons should be hittable")
        nextMonth.tap()
        Thread.sleep(forTimeInterval: 1)
        XCTAssertEqual(monthLabel(app).label, expectedNext, "next chevron should advance the month")
        attachScreenshot("rt-02-month-advanced")
        prevMonth.tap()
        Thread.sleep(forTimeInterval: 1)
        XCTAssertEqual(monthLabel(app).label, startMonth, "prev chevron should restore the month")

        // Re-verify keyboard first hit on the bottom talk input (the ledger search bar is a
        // plain TextField too, so target the talk field by its ledger placeholder).
        let talkField = app.textFields.matching(
            NSPredicate(format: "placeholderValue CONTAINS %@", "记一笔")
        ).firstMatch
        XCTAssertTrue(talkField.waitForExistence(timeout: 5), "ledger talk input should exist")
        talkField.tap()
        XCTAssertTrue(waitForSoftKeyboard(app, shown: true), "first tap on the talk input should show the keyboard")
        talkField.typeText("rt-draft")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.18)).tap()
        XCTAssertTrue(waitForSoftKeyboard(app, shown: false), "outside tap should dismiss the keyboard")
        Thread.sleep(forTimeInterval: 0.5)

        // The switcher must still be present and usable after keyboard dismissal.
        let afterKeyboardSwitcher = islandSwitcher(app)
        XCTAssertTrue(afterKeyboardSwitcher.exists && afterKeyboardSwitcher.isHittable,
                      "switcher should survive keyboard dismissal")
        XCTAssertTrue(openIslandSwitcher(app), "switcher should open after keyboard dismissal")
        attachScreenshot("rt-03-sheet-after-keyboard")

        // Round trip leg 1: ledger -> 生活试验台. Capsule title and page content must sync.
        selectIslandInSheet(app, name: "生活试验台")
        let lifeMarker = app.staticTexts["已完成天数"]
        XCTAssertTrue(lifeMarker.waitForExistence(timeout: 10), "life-lab content should render")
        Thread.sleep(forTimeInterval: 1)
        XCTAssertEqual(islandSwitcher(app).label, "换岛：生活试验台", "capsule title should sync to life lab")
        XCTAssertFalse(app.staticTexts["本月支出"].exists, "ledger content should be gone after switching")
        attachScreenshot("rt-04-on-life-lab")

        // Round trip leg 2: life lab -> ledger.
        XCTAssertTrue(openIslandSwitcher(app))
        selectIslandInSheet(app, name: "极简日常记账")
        XCTAssertTrue(ledgerSpend.waitForExistence(timeout: 10), "ledger content should return")
        Thread.sleep(forTimeInterval: 1)
        XCTAssertEqual(islandSwitcher(app).label, "换岛：极简日常记账", "capsule title should sync back to ledger")
        XCTAssertTrue(app.staticTexts["收支明细"].exists || app.staticTexts["本月分类支出分布"].exists,
                      "ledger lower sections should be present")
        attachScreenshot("rt-05-back-on-ledger")

        // Scrolling moves content; the switcher stays reachable and shows the current selection.
        let topMarker = app.staticTexts["本月支出"]
        XCTAssertTrue(topMarker.waitForExistence(timeout: 5))
        let frameBefore = topMarker.frame
        let scrollStart = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.62))
        let scrollEnd = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.22))
        scrollStart.press(forDuration: 0.05, thenDragTo: scrollEnd)
        Thread.sleep(forTimeInterval: 1)
        var scrolled = false
        if topMarker.exists {
            scrolled = topMarker.frame.origin.y != frameBefore.origin.y
        }
        if !scrolled {
            scrolled = app.staticTexts["收支明细"].waitForExistence(timeout: 3)
        }
        XCTAssertTrue(scrolled, "ledger content should scroll")

        XCTAssertTrue(openIslandSwitcher(app), "switcher should open after scrolling")
        let currentRow = scrollToIslandRow(app, name: "极简日常记账")
        let currentValue = (currentRow?.value as? String) ?? ""
        XCTAssertTrue(currentValue.contains("当前小岛"),
                      "ledger row should report the current-island state, got: \(currentValue)")
        app.buttons["完成"].tap()
        Thread.sleep(forTimeInterval: 1)
        attachScreenshot("rt-06-after-scroll")

        // Return the ledger to its top so the top metric stays realized across the background cycle.
        let topDragStart = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
        let topDragEnd = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.78))
        for _ in 0..<3 {
            topDragStart.press(forDuration: 0.05, thenDragTo: topDragEnd)
            Thread.sleep(forTimeInterval: 0.4)
        }

        // Background / foreground recovery preserves the island and keeps switching alive.
        XCUIDevice.shared.press(XCUIDevice.Button.home)
        Thread.sleep(forTimeInterval: 2)
        app.activate()
        Thread.sleep(forTimeInterval: 3)
        let foregroundSwitcher = islandSwitcher(app)
        XCTAssertTrue(foregroundSwitcher.waitForExistence(timeout: 10), "switcher should return after foreground")
        XCTAssertEqual(foregroundSwitcher.label, "换岛：极简日常记账", "ledger should survive background/foreground")
        XCTAssertTrue(app.staticTexts["本月支出"].waitForExistence(timeout: 10),
                      "ledger content should survive foreground")
        XCTAssertTrue(foregroundSwitcher.isHittable, "switcher should be hittable after foreground")

        XCTAssertTrue(openIslandSwitcher(app), "switcher should open after foreground")
        selectIslandInSheet(app, name: "生活试验台")
        XCTAssertTrue(app.staticTexts["已完成天数"].waitForExistence(timeout: 10),
                      "island should switch after background/foreground recovery")
        XCTAssertEqual(islandSwitcher(app).label, "换岛：生活试验台")
        attachScreenshot("rt-07-switch-after-foreground")

        // Return to the ledger to leave the device on the dense island.
        XCTAssertTrue(openIslandSwitcher(app))
        selectIslandInSheet(app, name: "极简日常记账")
        XCTAssertTrue(app.staticTexts["本月支出"].waitForExistence(timeout: 10))

        // The More menu also carries a guaranteed fallback island-switch entry.
        let more = app.buttons["更多"]
        XCTAssertTrue(more.waitForExistence(timeout: 5), "More menu should be present on the ledger")
        more.tap()
        Thread.sleep(forTimeInterval: 1)
        let fallback = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "切换小岛")).firstMatch
        XCTAssertTrue(fallback.waitForExistence(timeout: 5),
                      "More menu should expose the switch-island fallback entry")
        fallback.tap()
        XCTAssertTrue(app.buttons["完成"].waitForExistence(timeout: 6),
                      "fallback entry should open the island sheet")
        attachScreenshot("rt-08-more-fallback-sheet")
        app.buttons["完成"].tap()
        Thread.sleep(forTimeInterval: 1)
    }
}
