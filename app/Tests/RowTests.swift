import Foundation
import Testing
@testable import Comalli

@MainActor
struct RowTests {
    private let manager = FakeManager()
    private let library: ConnectionLibrary

    init() {
        library = .fake(profiles: MemoryStore(), manager: manager)
    }

    private func loadedTab(_ engine: DatabaseEngine, isReadOnly: Bool = false) async throws -> QueryTab {
        let profile = ConnectionProfile(name: "Pedidos", engine: engine, isReadOnly: isReadOnly)
        let tab = try #require(library.workspace(for: profile).selectedTab)
        tab.text = engine == .mongodb ? "{}" : "SELECT * FROM pedidos"
        await tab.run()
        return tab
    }

    @Test func sendsOnlyWhatWasWrittenInANewRow() async throws {
        let tab = try await loadedTab(.mysql)
        try await tab.startInserting()
        let document = try #require(tab.document)
        #expect(document.isNew)

        let text = document.content.text.replacing(#""cliente": null"#, with: #""cliente": "eva""#)
        try await tab.save(text, over: document)

        let sql = "INSERT INTO `tienda`.`pedidos` (`cliente`) VALUES ('eva')"
        #expect(await manager.server.executed.contains(sql))
    }

    @Test func documentsAreInsertedWhole() async throws {
        let tab = try await loadedTab(.mongodb)
        try await tab.startInserting()

        try await tab.save("{\"a\": 1}", over: try #require(tab.document))

        #expect(await manager.server.executed.contains("INSERT {\"a\": 1}"))
    }

    @Test func markedRowsAreDeletedOnSave() async throws {
        let tab = try await loadedTab(.mysql)
        tab.edit("eva", row: 0, column: 2)
        try await tab.toggleDeletion(of: [0, 1])
        #expect(tab.pending.cellCount == 0)
        try await tab.toggleDeletion(of: [1])
        #expect(tab.pending.deleted == [0])
        #expect(await !manager.server.executed.contains { $0.hasPrefix("DELETE") })

        try await tab.savePending()

        #expect(await manager.server.executed.contains(
            "DELETE FROM `tienda`.`pedidos` WHERE `id` = '7' LIMIT 1"
        ))
        #expect(tab.pending.isEmpty)
    }

    @Test func keysAreDeletedTogether() async throws {
        let tab = try await loadedTab(.redis)
        try await tab.toggleDeletion(of: [0, 1])
        try await tab.savePending()
        #expect(await manager.server.executed.contains("DELETE a,b"))
    }

    @Test func readOnlyConnectionsNeverChangeRows() async throws {
        let tab = try await loadedTab(.mysql, isReadOnly: true)
        await #expect(throws: CellEditError.readOnly) { try await tab.startInserting() }
        await #expect(throws: CellEditError.readOnly) { try await tab.toggleDeletion(of: [0]) }
    }

    @Test func sortsAndFiltersOverWhatWasRun() async throws {
        let tab = try await loadedTab(.mysql)

        await tab.toggleSort(by: "id")
        #expect(tab.refinement.sort == ColumnSort(column: "id", isDescending: false))
        await tab.toggleSort(by: "id")
        await tab.filter(row: 0, column: 2, excludes: false)
        #expect(tab.refinement.sort?.isDescending == true)
        #expect(tab.refinement.filters == [CellFilter(column: "cliente", operator: .equals, value: "ana")])
        await tab.toggleSort(by: "id")
        #expect(tab.refinement.sort == nil)

        await tab.run()
        #expect(tab.refinement == .none)
    }

    @Test func redisOnlyFiltersByType() async throws {
        let tab = try await loadedTab(.redis)
        #expect(tab.filterableColumns == ["Tipo"])
        #expect(!tab.canSort)
    }

    @Test func opensTheRelatedRowInItsDatabase() async throws {
        let tab = try await loadedTab(.mysql)
        await tab.workspace?.loadSchema(of: "tienda")
        #expect(tab.reference(ofColumn: 1) == nil)

        await tab.followReference(row: 0, column: 2)

        let opened = try #require(tab.workspace?.selectedTab)
        #expect(opened.target == "ventas")
        #expect(opened.text == "SELECT * FROM `clientes` WHERE `nombre` = 'ana'")
        #expect(opened.page != nil)
    }

    @Test func copiesInSeveralFormats() async throws {
        let tab = try await loadedTab(.mysql)
        tab.edit("eva", row: 0, column: 2)
        #expect(try tab.text(of: [0], as: .json).contains(#""cliente": "eva""#))
        #expect(try tab.text(of: [0], as: .insert).hasPrefix("INSERT INTO `tienda`.`pedidos`"))
    }

    @Test func runsEveryStatementAndStopsAtTheFirstError() async throws {
        let tab = try await loadedTab(.mysql)
        let previous = await manager.server.executed.count
        tab.text = "SELECT 1; SELECT 2"
        await tab.runAll()
        #expect(await manager.server.executed.dropFirst(previous) == ["SELECT 1", "SELECT 2"])

        tab.text = "SELECT 1; DROP TABLE pedidos"
        await tab.runAll()
        #expect(tab.unconfirmed?.statements.count == 2)
    }

    @Test func explainsWithoutReplacingTheResult() async throws {
        let tab = try await loadedTab(.postgres)
        let revision = tab.revision
        try await tab.explain()
        #expect(await manager.server.executed.last == "EXPLAIN SELECT * FROM pedidos")
        #expect(tab.plan != nil)
        #expect(tab.revision == revision)
    }

    @Test func reopensClosedTabsAndCyclesThroughThem() async throws {
        let tab = try await loadedTab(.mysql)
        let workspace = try #require(tab.workspace)
        workspace.openTab(text: "SELECT 9")
        workspace.selectTab(offset: 1)
        #expect(workspace.selectedTab === tab)
        workspace.selectTab(offset: -1)
        workspace.close(try #require(workspace.selectedTab))
        workspace.reopenTab()
        #expect(workspace.selectedTab?.text == "SELECT 9")
    }

    @Test func togglesLineComments() {
        #expect(LineComment.toggled("a\n\n  b") == "-- a\n\n--   b")
        #expect(LineComment.toggled("-- a\n\n--   b") == "a\n\n  b")
    }
}
