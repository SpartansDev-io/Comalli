import Foundation
import Testing
@testable import Comalli

@MainActor
struct QueryTabTests {
    private let shop = ConnectionProfile(name: "Pedidos")
    /// Las pestañas no retienen a la biblioteca.
    private let library: ConnectionLibrary
    private let manager = FakeManager()
    private let tab: QueryTab

    init() throws {
        library = .fake(profiles: MemoryStore([shop]), manager: manager)
        tab = try #require(library.workspace(for: shop).selectedTab)
    }

    private func visibleCell(_ tab: QueryTab) -> String? {
        tab.page?.rows.first?.first ?? nil
    }

    @Test func runningConnectsOnDemandAndPicksAUserDatabase() async throws {
        tab.text = "SELECT 1"

        await tab.run()

        #expect(library.status(of: shop.id).isConnected)
        #expect(visibleCell(tab) == "tienda:SELECT 1:0")
    }

    @Test func pagesBelongToTheExecutedQueryNotToTheEditedText() async throws {
        tab.text = "SELECT 1"
        await tab.run()
        tab.text = "SELECT 2"

        await tab.showNextPage()
        await tab.showNextPage()
        #expect(visibleCell(tab) == "tienda:SELECT 1:2")
        #expect(!tab.hasNextPage)

        await tab.showPreviousPage()
        #expect(visibleCell(tab) == "tienda:SELECT 1:1")
        #expect(tab.pageNumber == 2)
    }

    @Test func failureKeepsTheReasonAndMarksTheConnection() async throws {
        let library = ConnectionLibrary.fake(
            profiles: MemoryStore([shop]),
            manager: FakeManager(failure: .Unreachable(detail: "sin red"))
        )
        let tab = try #require(library.workspace(for: shop).selectedTab)

        await tab.run()

        #expect(tab.errorMessage?.contains("sin red") == true)
        #expect(!library.status(of: shop.id).isConnected)
        #expect(!tab.isRunning)
        #expect(tab.page == nil && !tab.hasPreviousPage)
    }

    @Test func runsTheStatementUnderTheCursorOrTheSelection() async throws {
        tab.text = "SELECT '🌮'; SELECT 2;\nSELECT 3"

        tab.selection = NSRange(location: 15, length: 0)
        await tab.run()
        #expect(visibleCell(tab) == "tienda:SELECT 2:0")

        tab.selection = NSRange(location: 0, length: 6)
        await tab.run()
        #expect(visibleCell(tab) == "tienda:SELECT:0")
    }

    @Test func dangerousStatementsWaitForConfirmation() async throws {
        tab.text = "DELETE FROM pedidos"

        await tab.run()
        let risk = try #require(tab.unconfirmed)
        #expect(tab.page == nil)

        await tab.execute(risk.text)
        #expect(tab.page != nil)
    }

    @Test func changingRowsWaitsInATransactionUntilConfirmed() async throws {
        let workspace = library.workspace(for: shop)
        tab.text = "UPDATE pedidos SET total = 0 WHERE id = 1"

        await tab.run()
        #expect(tab.page?.affectedRows == 1)
        #expect(workspace.isInTransaction)

        try await workspace.endTransaction(commit: true)
        #expect(!workspace.isInTransaction)
        #expect(await manager.server.executed == [tab.text, "COMMIT"])
        await #expect(throws: ConnectionError.TransactionLost) {
            try await workspace.endTransaction(commit: true)
        }
    }

    @Test func neverWritesWithoutReviewWhenTheTransactionExpired() async {
        let workspace = library.workspace(for: shop)
        tab.text = "UPDATE pedidos SET total = 0 WHERE id = 1"
        await tab.run()
        await manager.server.expireTransaction()

        await tab.run()
        #expect(tab.errorMessage == ConnectionError.TransactionLost.localizedDescription)
        #expect(!workspace.isInTransaction)
        #expect(await manager.server.executed.count == 1)

        await tab.run()
        #expect(workspace.isInTransaction)
    }

    @Test func warnsBeforeAnImplicitCommit() async {
        tab.text = "UPDATE pedidos SET total = 0 WHERE id = 1"
        await tab.run()
        tab.text = "CREATE TABLE nueva (id INT)"

        await tab.run()

        #expect(tab.unconfirmed != nil)
        #expect(await manager.server.executed.count == 1)
    }

    @Test func nothingToConfirmWhenNoRowChanges() async {
        tab.text = "DELETE FROM pedidos WHERE cliente = 'nadie'"

        await tab.run()

        #expect(tab.page?.affectedRows == 0)
        #expect(!library.workspace(for: shop).isInTransaction)
    }

    @Test func editingACellCommitsOnlyIfTheRowChanged() async throws {
        let columns = ["id", "cliente"].map {
            EditableColumn(name: $0, isPrimaryKey: $0 == "id", isBinary: false)
        }
        let cell = try EditableCell(
            row: ["7", "ana"],
            column: 1,
            table: EditableTable(database: "tienda", schema: nil, name: "pedidos", columns: columns),
            keyColumns: ["id"],
            dialect: .mySql
        )

        await tab.run()
        let position = tab.position
        let previous = await manager.server.executed.count
        try await tab.apply("eva", to: cell)
        #expect(tab.position == position)
        let sql = "UPDATE `tienda`.`pedidos` SET `cliente` = 'eva' WHERE `id` = '7' LIMIT 1"
        #expect(await manager.server.executed.dropFirst(previous).prefix(2) == [sql, "COMMIT"])

        await #expect(throws: CellEditError.rowNotUpdated) {
            try await tab.apply("nadie", to: cell)
        }
        #expect(await !manager.server.isInTransaction)
    }

    @Test func aCellNeedsItsWholePrimaryKey() {
        let columns = [
            EditableColumn(name: "id", isPrimaryKey: true, isBinary: false),
            EditableColumn(name: "foto", isPrimaryKey: false, isBinary: true)
        ]
        let table = EditableTable(database: "tienda", schema: nil, name: "pedidos", columns: columns)

        #expect(throws: CellEditError.missingKey) {
            try EditableCell(row: ["7", nil], column: 0, table: table, keyColumns: ["id", "linea"], dialect: .mySql)
        }
        #expect(throws: CellEditError.binary) {
            try EditableCell(row: ["7", nil], column: 1, table: table, keyColumns: ["id"], dialect: .mySql)
        }
    }
}
