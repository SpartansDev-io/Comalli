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
            editable: nil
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
            startedTransaction: false, editable: nil
        )
        let second = QueryPage(
            columns: ["c"], rows: [["1"]], nextCursor: nil, affectedRows: nil,
            startedTransaction: false, editable: nil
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
            editable: nil
        )
        let few = QueryPage(
            columns: ["b", "c"], rows: [["2", "3"]], nextCursor: nil, affectedRows: nil,
            startedTransaction: false, editable: nil
        )

        coordinator.show(many, revision: 1, position: 1, in: table)
        window.layoutIfNeeded()
        coordinator.show(few, revision: 2, position: 2, in: table)
        window.layoutIfNeeded()

        #expect(table.numberOfRows == 1)
        #expect(table.tableColumns.count == 2)
    }
}
