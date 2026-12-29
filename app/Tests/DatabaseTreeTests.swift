import Foundation
import Testing
@testable import Comalli

@MainActor
struct DatabaseTreeTests {
    private let shop = ConnectionProfile(name: "Pedidos")

    private func workspace(targets: [String], engine: DatabaseEngine = .mysql) async -> Workspace {
        var profile = shop
        profile.engine = engine
        let library = ConnectionLibrary.fake(
            profiles: MemoryStore([profile]),
            manager: FakeManager(targets: targets)
        )
        self.library.value = library
        await library.load()
        let workspace = library.workspace(for: profile)
        await workspace.loadTargets()
        return workspace
    }

    /// El espacio de trabajo no retiene a su biblioteca.
    private final class Box {
        var value: ConnectionLibrary?
    }
    private let library = Box()

    @Test func pinnedDatabasesGoFirstAndSystemOnesLast() async {
        let workspace = await workspace(targets: ["a", "mysql", "sys", "ventas", "z"])
        workspace.togglePin(of: "z")
        #expect(workspace.databases.map(\.name) == ["z", "a", "ventas", "mysql", "sys"])
        #expect(workspace.saved.pinnedDatabases == ["z"])

        workspace.togglePin(of: "z")
        #expect(workspace.databases.map(\.name) == ["a", "ventas", "z", "mysql", "sys"])
    }

    @Test func searchFindsDatabasesAndTheirLoadedTables() async throws {
        let workspace = await workspace(targets: ["almacén", "clientes_mx", "tienda"])
        let library = try #require(library.value)
        #expect(workspace.databases(matching: "CLIENTES").map(\.name) == ["clientes_mx"])
        #expect(workspace.databases(matching: "pedidos").isEmpty)
        #expect(library.groups(matching: "clientes_mx").count == 1)

        await workspace.loadSchema(of: "tienda")
        #expect(workspace.databases(matching: "pedidos").map(\.name) == ["tienda"])
    }

    @Test func choosingADatabaseNeverMovesAWrittenQuery() async throws {
        let workspace = await workspace(targets: ["a", "b", "c"])
        let first = try #require(workspace.selectedTab)
        workspace.show(database: "b")
        #expect(workspace.tabs.count == 1)
        #expect(first.target == "b")

        first.text = "DELETE FROM pedidos"
        workspace.show(database: "c")
        #expect(first.target == "b")
        #expect(workspace.selectedTab?.target == "c")
        workspace.show(database: "a")
        #expect(workspace.tabs.count == 2)

        workspace.show(database: "b")
        #expect(workspace.selectedTab?.id == first.id)
        #expect(!workspace.takeEditorFocus(for: first))
    }

    @Test func retryingNeverMovesAWrittenQuery() async throws {
        let library = ConnectionLibrary.fake(
            profiles: MemoryStore([shop]),
            manager: FakeManager(targets: ["a", "b"])
        )
        await library.load()
        let workspace = library.workspace(for: shop)
        let tab = try #require(workspace.selectedTab)
        tab.text = "DELETE FROM pedidos"
        tab.target = "ya_no_existe"
        await workspace.loadTargets()
        #expect(tab.target == "ya_no_existe")

        let failing = ConnectionLibrary.fake(
            profiles: MemoryStore([shop]),
            manager: FakeManager(failure: .Timeout(seconds: 5))
        )
        await failing.load()
        let offline = failing.workspace(for: shop)
        offline.selectedTab?.target = "b"
        await offline.loadTargets()
        #expect(offline.errorMessage != nil)
        #expect(offline.selectedTab?.target == "b")
    }

    @Test func alternatingWithAWrittenQueryReusesTheEmptyTab() async throws {
        let workspace = await workspace(targets: ["a", "b", "c", "d"])
        workspace.selectedTab?.text = "SELECT 1"
        for database in ["b", "a", "c", "a", "d"] {
            workspace.show(database: database)
        }
        #expect(workspace.tabs.count == 2)
        #expect(workspace.selectedTab?.target == "d")
        #expect(workspace.tabs.first?.target == "a")
    }

    @Test func mongoGroupsCollectionsByDatabase() async {
        let workspace = await workspace(
            targets: ["admin.system.users", "tienda.pedidos", "tienda.pedidos.viejos"],
            engine: .mongodb
        )
        #expect(workspace.databases.map(\.name) == ["tienda", "admin"])
        #expect(workspace.databases[0].collections.map(workspace.collectionName) == ["pedidos", "pedidos.viejos"])
        #expect(workspace.databases(matching: "viejos").map(\.name) == ["tienda"])
    }

    @Test func postgresTablesKeepTheirSchema() async throws {
        let workspace = await workspace(targets: ["tienda"], engine: .postgres)
        let orders = TableInfo.orders
        await workspace.browse(orders.renamed("pedidos", schema: "ventas"), in: "tienda")
        #expect(workspace.selectedTab?.text == "SELECT * FROM ventas.pedidos")

        await workspace.browse(orders.renamed("pedidos", schema: "public"), in: "tienda")
        #expect(workspace.selectedTab?.text == "SELECT * FROM pedidos")
    }

    @Test func reloadingShowsNewDatabasesAndForgetsOldTables() async throws {
        let manager = FakeManager(targets: ["tienda"])
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]), manager: manager)
        await library.load()
        let workspace = library.workspace(for: shop)
        await workspace.loadTargets()
        await workspace.loadSchema(of: "tienda")
        await manager.server.replaceTargets(["tienda", "ventas"])

        await workspace.reloadSchema()

        #expect(workspace.targets == ["tienda", "ventas"])
        #expect(workspace.schemas.isEmpty)
        #expect(!workspace.isReloading)
    }

    @Test func aFailedReloadKeepsTheTreeAndSaysWhy() async throws {
        let manager = FakeManager(targets: ["tienda"], targetsFailure: .Timeout(seconds: 30))
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]), manager: manager)
        await library.load()
        let workspace = library.workspace(for: shop)
        await workspace.loadSchema(of: "tienda")

        await workspace.reloadSchema()

        #expect(workspace.schemas["tienda"] != nil)
        #expect(library.errorMessage != nil)
    }

    @Test func creatingADatabaseShowsItInTheTree() async throws {
        let manager = FakeManager(targets: ["tienda"])
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]), manager: manager)
        await library.load()
        let workspace = library.workspace(for: shop)
        await workspace.loadTargets()
        await manager.server.replaceTargets(["tienda", "ventas"])

        await workspace.selectedTab?.execute("SELECT 1")
        #expect(workspace.targets == ["tienda"])
        await workspace.selectedTab?.execute("create database ventas")
        #expect(workspace.targets == ["tienda", "ventas"])
    }

    @Test func emptyingACollectionQuotesItsName() {
        #expect(
            SQLTemplate.emptying(collection: #"a.b"c\d"#)
                == #"db.getCollection("a.b\"c\\d").deleteMany({})"#
        )
    }
}
