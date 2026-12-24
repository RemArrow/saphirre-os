import QtQuick
import QtTest
import Saphirre.Ui

TestCase {
    id: test
    name: "Saphirre"
    width: 780
    height: 620
    visible: true
    when: windowShown

    Column {
        x: 12; y: 10; spacing: 10
        CutButton { id: button; text: "Next"; kind: "primary" }
        CutField { id: field; label: "Name"; placeholderText: "Enter a name" }
        CutCheck { id: check; text: "Check" }
        CutRadio { id: radio; text: "Radio" }
        ChoiceCard { id: card; title: "Development"; detail: "Git" }
        CutCombo { id: combo; model: ["One", "Two", "Three"] }
        CutProgress { id: progress; value: 0.45 }
    }
    StepRail {
        id: rail
        x: 400; width: 250; y: 10
        steps: ["First", "Second", "Third"]
        onStepRequested: index => current = index
    }
    CutScroll {
        id: scroll
        x: 400; width: 260; y: 200; height: 200
        contentWidth: availableWidth
        Column {
            Repeater {
                model: 20
                Text { text: "Row"; height: 48 }
            }
        }
    }
    SignalSpy { id: clicks; target: button; signalName: "clicked" }

    function test_palette() {
        for (const dark of [false, true]) {
            Theme.dark = dark
            compare(button.background.ink, Theme.accentText)
            compare(field.color, Theme.text)
            compare(check.contentItem.color, Theme.text)
            compare(card.background.lineColor, card.checked ? Theme.focus : Theme.line)
            compare(combo.contentItem.color, Theme.text)
            compare(scroll.background.lineColor.a, 0)
        }
    }

    function test_button() {
        button.forceActiveFocus(Qt.TabFocusReason)
        verify(button.background.focused)
        keyClick(Qt.Key_Space)
        compare(clicks.count, 1)
        mouseMove(button, 15, 12)
        tryCompare(button.background, "hot", true)
        mousePress(button, 15, 12)
        verify(button.background.held)
        mouseRelease(button, 15, 12)
        button.enabled = false
        mouseClick(button)
        compare(clicks.count, 2)
        button.enabled = true
    }

    function test_combo() {
        mouseClick(combo)
        tryCompare(combo.popup, "visible", true)
        verify(combo.popup.height >= 132)
        tryCompare(combo.popup, "opened", true)
        waitForRendering(combo.popup.contentItem)
        mouseClick(combo.popup.contentItem, 32, 64)
        tryCompare(combo, "currentIndex", 1)
        combo.forceActiveFocus()
        keyClick(Qt.Key_Down)
        compare(combo.displayText, "Three")
    }

    function test_field() {
        mouseClick(field, 20, field.height - 20)
        verify(field.activeFocus)
        keyClick(Qt.Key_A)
        compare(field.text, "a")
        field.error = "Invalid"
        verify(field.background.height >= 44)
        keyClick(Qt.Key_Tab)
        verify(check.activeFocus)
    }

    function test_options() {
        for (const item of [check, radio, card]) {
            verify(item.height >= 44 && item.width >= 44)
            item.forceActiveFocus()
            keyClick(Qt.Key_Space)
            verify(item.checked)
        }
        mouseClick(rail, 36, 72)
        compare(rail.current, 1)
    }

    function test_progress() {
        progress.indeterminate = true
        wait(120)
        progress.indeterminate = false
        compare(progress.contentItem.children[1].x, 0)
        progress.value = 1.1
        compare(progress.value, 1)
    }

    function test_scroll() {
        verify(scroll.contentHeight > scroll.height)
        scroll.forceActiveFocus()
        keyClick(Qt.Key_Down)
        tryVerify(() => scroll.contentItem.contentY > 0)
    }
}
