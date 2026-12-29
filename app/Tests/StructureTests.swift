import Foundation
import Testing
@testable import Comalli

@MainActor
struct StructureTests {
    private let manager = FakeManager()
    private let library: ConnectionLibrary
    private let path = TablePath(database: "tienda", schema: nil, name: "pedidos")

    init() {
        library = .fake(profiles: MemoryStore(), manager: manager)
    }

    private func workspace(_ engine: DatabaseEngine, isReadOnly: Bool = false) -> Workspace {
        library.workspace(for: ConnectionProfile(name: "a", engine: engine, isReadOnly: isReadOnly))
    }

    @Test func appliesOnlyWhatChanged() async throws {
        let workspace = workspace(.mysql)
        var draft = StructureDraft(try await workspace.structure(of: path), of: path)
        #expect(draft.changes.isEmpty)

        draft.columns[1].dataType = "varchar(20)"
        draft.columns.append(StructureDraft.Column())
        #expect(draft.isIncomplete)
        draft.columns[2].name = "total"
        draft.columns[2].dataType = "int"
        draft.columns[2].defaultValue = "0"
        draft.indexes[0].isDropped = true
        #expect(!draft.isIncomplete && !draft.losesData)
        try await workspace.apply(draft.changes, to: path)

        #expect(await manager.server.executed == ["""
        ALTER TABLE `tienda`.`pedidos`
          DROP INDEX `i`,
          CHANGE COLUMN `nota` `nota` varchar(20) NULL,
          ADD COLUMN `total` int NULL DEFAULT 0
        """])
    }

    @Test func foreignKeysPointToTheSameDatabaseUnlessTold() {
        var key = StructureDraft.Key()
        key.table = "clientes"
        #expect(key.definition(from: path).table.database == "tienda")
        key.table = "ventas.clientes"
        #expect(key.definition(from: path).table.database == "ventas")
        let postgres = TablePath(database: "tienda", schema: "public", name: "pedidos")
        #expect(key.definition(from: postgres).table.schema == "ventas")
    }

    @Test func mongoOnlyChangesIndexes() async throws {
        let workspace = workspace(.mongodb)
        var draft = StructureDraft(.orders, of: path)
        draft.indexes[0].isDropped = true
        let statements = workspace.statements(for: draft.changes, on: path)
        #expect(statements.count == 1)
        #expect(statements.first?.contains("dropIndexes") == true)
    }

    @Test func readsAndReplacesAProcedure() async throws {
        let workspace = workspace(.mysql)
        await workspace.loadObjects(of: "tienda")
        #expect(workspace.objects["tienda"] == [.procedure])

        try await workspace.replace(.procedure, original: "viejo", with: "nuevo", in: "tienda")

        #expect(await manager.server.executed == ["DROP PROCEDURE `tienda`.`cierre`", "nuevo"])
        #expect(workspace.objects["tienda"] == nil)
    }

    @Test func readOnlyConnectionsNeverChangeStructure() async {
        let workspace = workspace(.mysql, isReadOnly: true)
        await #expect(throws: CellEditError.readOnly) {
            try await workspace.create("CREATE VIEW v AS SELECT 1", in: "tienda")
        }
    }
}
