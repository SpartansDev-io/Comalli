import AppKit
import Testing
@testable import Comalli

@MainActor
struct ResultGridTests {
    private let coordinator = ResultGrid.Coordinator()
    private let table = NSTableView()

    private func cell(row: Int, column: Int) -> NSTextField? {
        let column = table.tableColumns[column]
        return coordinator.tableView(table, viewFor: column, row: row) as? NSTextField
    }

    @Test func showsRepeatedColumnNamesAndNulls() {
        let page = QueryPage(
            columns: ["id", "id"],
            rows: [["1", nil], ["2", "x"]],
            nextCursor: nil,
            affectedRows: nil,
            startedTransaction: false,
            editable: nil, rowIds: []
        )

        coordinator.show(page, revision: 1, position: 1, in: table)

        #expect(table.tableColumns.map(\.title) == ["id", "id"])
        #expect(coordinator.numberOfRows(in: table) == 2)
        #expect(cell(row: 0, column: 1)?.stringValue == "NULL")
        #expect(cell(row: 1, column: 1)?.stringValue == "x")
        #expect(coordinator.tabSeparated([0, 1]) == "1\tNULL\n2\tx")
    }

    @Test func replacesColumnsWhenTheQueryChanges() {
        let first = QueryPage(
            columns: ["a", "b"], rows: [], nextCursor: nil, affectedRows: nil,
            startedTransaction: false, editable: nil, rowIds: []
        )
        let second = QueryPage(
            columns: ["c"], rows: [["1"]], nextCursor: nil, affectedRows: nil,
            startedTransaction: false, editable: nil, rowIds: []
        )

        coordinator.show(first, revision: 1, position: 1, in: table)
        coordinator.show(second, revision: 2, position: 2, in: table)

        #expect(table.tableColumns.map(\.title) == ["c"])
        #expect(cell(row: 0, column: 0)?.stringValue == "1")
    }

    @Test func aSmallerResultWithOtherColumnsReplacesAVisibleOne() {
        table.dataSource = coordinator
        table.delegate = coordinator
        let scrollView = NSScrollView(frame: NSRect(x: 0, y: 0, width: 400, height: 400))
        scrollView.documentView = table
        let window = NSWindow(contentRect: scrollView.frame, styleMask: [], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = scrollView
        let many = QueryPage(
            columns: ["a"],
            rows: Array(repeating: ["1"], count: 50),
            nextCursor: nil,
            affectedRows: nil,
            startedTransaction: false,
            editable: nil, rowIds: []
        )
        let few = QueryPage(
            columns: ["b", "c"], rows: [["2", "3"]], nextCursor: nil, affectedRows: nil,
            startedTransaction: false, editable: nil, rowIds: []
        )

        coordinator.show(many, revision: 1, position: 1, in: table)
        window.layoutIfNeeded()
        coordinator.show(few, revision: 2, position: 2, in: table)
        window.layoutIfNeeded()

        #expect(table.numberOfRows == 1)
        #expect(table.tableColumns.count == 2)
    }

    @Test func typingInACellCommitsWithReturnAndDiscardsWithEscape() async throws {
        table.dataSource = coordinator
        table.delegate = coordinator
        let scrollView = NSScrollView(frame: NSRect(x: 0, y: 0, width: 600, height: 400))
        scrollView.documentView = table
        let window = NSWindow(contentRect: scrollView.frame, styleMask: [], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = scrollView
        var commits: [String?] = []
        coordinator.actions = ResultGrid.Actions(
            canEditInline: { _, _ in true },
            commit: { value, _, _ in commits.append(value) },
            openEditor: { _, _ in },
            openRow: { _ in },
            rowTitle: "",
            clear: nil,
            isReadOnly: false
        )
        let page = QueryPage(
            columns: ["a", "b"], rows: [["1", nil]], nextCursor: nil, affectedRows: nil,
            startedTransaction: false, editable: nil, rowIds: []
        )
        coordinator.show(page, revision: 1, position: 1, in: table)
        window.layoutIfNeeded()

        try await type("x", column: 0, then: #selector(NSResponder.insertTab))
        #expect(commits == ["x"])
        // Tab dejó abierta la celda NULL de al lado: sin escribir, no cambia.
        for _ in 0..<100 where coordinator.editing == nil {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(coordinator.editing?.column == 1)
        press(#selector(NSResponder.insertNewline))
        #expect(commits.count == 1)

        try await type("y", column: 0, then: #selector(NSResponder.cancelOperation))
        // Al escribir ya queda pendiente; Esc devuelve el valor anterior.
        #expect(commits == ["x", "y", "1"])
        #expect(coordinator.editing == nil)
    }

    private func type(_ text: String, column: Int, then selector: Selector) async throws {
        coordinator.beginEditing(row: 0, column: column)
        for _ in 0..<100 where coordinator.editing == nil {
            try await Task.sleep(for: .milliseconds(10))
        }
        let field = try #require(coordinator.editing?.cell)
        field.stringValue = text
        coordinator.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field))
        press(selector)
    }

    private func press(_ selector: Selector) {
        guard let field = coordinator.editing?.cell else { return }
        _ = coordinator.control(field, textView: NSTextView(), doCommandBy: selector)
    }

    @Test func theMenuActsOnTheClickedCell() {
        let table = ClickedTableView()
        var cleared: [Int] = []
        var opened: [Int] = []
        func show(isReadOnly: Bool) -> NSMenu {
            coordinator.actions = ResultGrid.Actions(
                canEditInline: { _, _ in true },
                commit: { _, _, _ in },
                openEditor: { _, _ in },
                openRow: { opened.append($0) },
                rowTitle: "Editar fila",
                clear: { _, column in cleared.append(column) },
                isReadOnly: isReadOnly
            )
            let menu = coordinator.makeMenu()
            coordinator.menuNeedsUpdate(menu)
            return menu
        }
        let page = QueryPage(
            columns: ["a"], rows: [["1"]], nextCursor: nil, affectedRows: nil,
            startedTransaction: false, editable: nil, rowIds: []
        )
        coordinator.show(page, revision: 1, position: 1, in: table)

        let menu = show(isReadOnly: false)
        #expect(menu.items.last?.title == "Editar fila")
        menu.update()
        menu.performActionForItem(at: menu.indexOfItem(withTitle: "Poner NULL"))
        menu.performActionForItem(at: menu.indexOfItem(withTitle: "Editar fila"))
        #expect(cleared == [0])
        #expect(opened == [0])

        let locked = show(isReadOnly: true)
        let enabled = locked.items.filter { !$0.isSeparatorItem && coordinator.validateMenuItem($0) }
        #expect(enabled.map(\.title) == ["Copiar celda", "Editar fila"])
    }

    @Test func marksChangedCells() {
        let page = QueryPage(
            columns: ["a"], rows: [["1"]], nextCursor: nil, affectedRows: nil,
            startedTransaction: false, editable: nil, rowIds: []
        )
        coordinator.show(page, revision: 1, position: 1, in: table)
        var pending = PendingEdits()
        pending.set("2", row: 0, column: 0, original: "1")

        coordinator.show(pending)

        #expect(cell(row: 0, column: 0)?.stringValue == "2")
        #expect(cell(row: 0, column: 0)?.drawsBackground == true)
        #expect(coordinator.tabSeparated([0]) == "2")
    }
}

private final class ClickedTableView: NSTableView {
    override var clickedRow: Int { 0 }
    override var clickedColumn: Int { 0 }
}
