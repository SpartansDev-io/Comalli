import Foundation
import Testing
@testable import Comalli

@MainActor
struct EditingTests {
    private let manager = FakeManager()
    private let library: ConnectionLibrary

    init() {
        library = .fake(profiles: MemoryStore(), manager: manager)
    }

    private func loadedTab(_ engine: DatabaseEngine, isReadOnly: Bool = false) async throws -> QueryTab {
        let profile = ConnectionProfile(name: "Pedidos", engine: engine, isReadOnly: isReadOnly)
        let tab = try #require(library.workspace(for: profile).selectedTab)
        tab.text = engine == .mongodb ? "{}" : "SELECT"
        await tab.run()
        return tab
    }

    @Test func savesEveryChangedRowInOneTransaction() async throws {
        let tab = try await loadedTab(.mysql)
        let previous = await manager.server.executed.count

        tab.edit("eva", row: 0, column: 2)
        tab.edit(nil, row: 1, column: 2)
        tab.edit("x", row: 1, column: 0)
        #expect(tab.pending.cellCount == 3)
        #expect(tab.cell(row: 1, column: 2)?.value == nil)
        try await tab.savePending()

        let executed = await manager.server.executed.dropFirst(previous)
        #expect(executed.prefix(3) == [
            "UPDATE `tienda`.`pedidos` SET `cliente` = 'eva' WHERE `id` = '7' LIMIT 1",
            "UPDATE `tienda`.`pedidos` SET `eco` = 'x', `cliente` = NULL WHERE `id` = '8' LIMIT 1",
            "COMMIT"
        ])
        #expect(tab.pending.isEmpty)
    }

    @Test func undoesEveryRowIfOneFails() async throws {
        let tab = try await loadedTab(.mysql)
        tab.edit("eva", row: 0, column: 2)
        tab.edit("nadie", row: 1, column: 2)

        await #expect(throws: CellEditError.rowNotUpdated) { try await tab.savePending() }

        #expect(await manager.server.executed.last == "ROLLBACK")
        #expect(tab.pending.cellCount == 2)
    }

    @Test func returningToTheOriginalValueRemovesTheChange() async throws {
        let tab = try await loadedTab(.mysql)

        tab.edit("eva", row: 0, column: 2)
        tab.edit("ana", row: 0, column: 2)

        #expect(tab.pending.isEmpty)
    }

    @Test func pendingChangesAreNotLostByShowingOtherRows() async throws {
        let tab = try await loadedTab(.mysql)
        tab.edit("eva", row: 0, column: 2)

        await tab.showNextPage()
        await tab.run()
        #expect(tab.pageNumber == 1)
        #expect(tab.pending.cellCount == 1)
        #expect(tab.notice != nil)
        #expect(library.hasPendingEdits)
        tab.workspace?.openTab()
        tab.workspace?.close(tab)
        #expect(tab.workspace?.selectedTab === tab)

        tab.discardPending()
        await tab.showNextPage()
        #expect(tab.pageNumber == 2)
    }

    @Test func documentsKeepWhatFailedToSave() async throws {
        let tab = try await loadedTab(.mongodb)
        tab.edit("eva", row: 0, column: 2)
        tab.edit("nadie", row: 1, column: 2)

        await #expect(throws: ConnectionError.RowChanged) { try await tab.savePending() }

        #expect(await manager.server.executed.last == "a:cliente=eva")
        #expect(tab.pending.rows.keys.sorted() == [1])
    }

    @Test func editsOnlyTheColumnsThatChangedInTheJSON() async throws {
        let tab = try await loadedTab(.mysql)
        let previous = await manager.server.executed.count
        let document = try await tab.document(at: 0)
        #expect(document.obstacle == nil)

        try await tab.save(document.content.text.replacing("ana", with: "eva"), over: document)

        let sql = "UPDATE `tienda`.`pedidos` SET `cliente` = 'eva' WHERE `id` = '7' LIMIT 1"
        #expect(await manager.server.executed.dropFirst(previous).prefix(2) == [sql, "COMMIT"])
    }

    @Test func aReadOnlyConnectionShowsButDoesNotEdit() async throws {
        let tab = try await loadedTab(.mongodb, isReadOnly: true)

        await #expect(throws: CellEditError.readOnly) { try await tab.editMode(row: 0, column: 2) }
        #expect(try await tab.document(at: 0).obstacle != nil)
    }

    @Test func picksWhereToEditEachCell() async throws {
        let sql = try await loadedTab(.mysql)
        #expect(try await sql.editMode(row: 0, column: 2) == .inline)
        await #expect(throws: CellEditError.binary) { try await sql.editMode(row: 0, column: 3) }

        #expect(CellEditMode(value: nil) == .inline)
        #expect(CellEditMode(value: "a\nb") == .window)
        #expect(CellEditMode(value: "[1]") == .window)
        #expect(CellEditMode(value: String(repeating: "a", count: 2_001)) == .document)
    }

    @Test func redisCollectionsAndLongValuesOpenComplete() async throws {
        let profile = ConnectionProfile(name: "Caché", engine: .redis)
        let workspace = library.workspace(for: profile)
        let page = QueryPage(
            columns: ["Key", "Tipo", "TTL", "Valor"],
            rows: [["a", "string", "9 s", "x"], ["b", "list", "9 s", "2 elementos"], ["c", "string", "9 s", "x…"]],
            nextCursor: nil,
            affectedRows: nil,
            startedTransaction: false,
            editable: nil,
            rowIds: ["61", "62", "63"]
        )

        #expect(try await workspace.editMode(row: 0, column: 3, of: page) == .inline)
        #expect(try await workspace.editMode(row: 1, column: 3, of: page) == .document)
        #expect(try await workspace.editMode(row: 2, column: 3, of: page) == .document)
        #expect(try await workspace.editMode(row: 1, column: 2, of: page) == .inline)
        await #expect(throws: CellEditError.fixed("Tipo")) {
            try await workspace.editMode(row: 0, column: 1, of: page)
        }
    }

    @Test func aRowNeedsItsWholePrimaryKey() {
        #expect(throws: CellEditError.missingKey) {
            try EditableRow(
                cells: ["x", "7", "ana", nil],
                table: .orders,
                keyColumns: ["id", "linea"],
                dialect: .mySql
            )
        }
    }
}
