import Foundation
import Testing
@testable import Comalli

@MainActor
struct WorkspaceTests {
    private let shop = ConnectionProfile(name: "Pedidos")

    @Test func tabsSurviveARestart() async throws {
        let tabs = MemoryStore<WorkspaceRegistry.Saved>()
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]), tabs: tabs)
        await library.load()
        let workspace = library.workspace(for: shop)
        workspace.openTab(text: "SELECT 2", target: "tienda")
        workspace.openTab(text: "CREATE USER ana IDENTIFIED BY 'x'")
        workspace.selectedTabID = workspace.tabs[1].id
        await library.saveWorkspaces()

        let restarted = ConnectionLibrary.fake(profiles: MemoryStore([shop]), tabs: tabs)
        await restarted.load()
        let restored = restarted.workspace(for: shop)

        #expect(restored.tabs.map(\.text) == ["SHOW TABLES", "SELECT 2", ""])
        #expect(restored.selectedTab?.text == "SELECT 2")
        #expect(restored.selectedTab?.target == "tienda")
    }

    @Test func editingTheConnectionKeepsItsTabs() async throws {
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]))
        await library.load()
        library.workspace(for: shop).openTab(text: "SELECT 2")
        var renamed = shop
        renamed.name = "Ventas"

        try await library.save(renamed, password: "")

        #expect(library.workspace(for: renamed).tabs.count == 2)
        #expect(library.workspace(for: renamed).profile == renamed)
    }

    @Test func closingTheSelectedTabSelectsItsNeighbour() throws {
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]))
        let workspace = library.workspace(for: shop)
        workspace.openTab(text: "2")
        workspace.openTab(text: "3")

        workspace.close(try #require(workspace.selectedTab))
        #expect(workspace.selectedTab?.text == "2")

        workspace.close(workspace.tabs[0])
        workspace.close(workspace.tabs[0])
        #expect(workspace.tabs.map(\.text) == ["2"])
    }

    @Test func splittingShowsTwoTabsAndClosingOneJoinsThem() throws {
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]))
        let workspace = library.workspace(for: shop)
        let first = try #require(workspace.selectedTab)

        #expect(!workspace.takeEditorFocus(for: first))
        workspace.toggleSplit()
        #expect(workspace.visibleTabs.count == 2)
        #expect(!workspace.takeEditorFocus(for: first))
        #expect(workspace.takeEditorFocus(for: workspace.tabs[1]))
        #expect(!workspace.takeEditorFocus(for: workspace.tabs[1]))
        #expect(workspace.selectedTab?.id == workspace.tabs[1].id)

        workspace.selectedTabID = first.id
        #expect(workspace.visibleTabs.map(\.id) == workspace.tabs.map(\.id))
        #expect(workspace.snapshot.splitTabID == workspace.tabs[1].id)

        workspace.openTab(text: "3")
        #expect(workspace.visibleTabs.map(\.text) == ["3", ""])

        workspace.close(try #require(workspace.selectedTab))
        #expect(!workspace.isSplit)
        #expect(workspace.selectedTab?.text.isEmpty == true)
    }

    @Test func browsingATableReusesAnEmptyTab() async {
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]))
        let workspace = library.workspace(for: shop)

        await workspace.browse(.orders, in: "tienda")
        #expect(workspace.tabs.count == 1)
        workspace.openTab()
        await workspace.browse(TableInfo.orders.renamed("líneas-pedido"), in: "tienda")

        #expect(workspace.tabs.count == 2)
        #expect(workspace.selectedTab?.text == "SELECT * FROM `líneas-pedido`")
        #expect(workspace.selectedTab?.page != nil)
    }

    @Test func rowsAndExportsUseTheExecutedPage() async throws {
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]))
        let tab = try #require(library.workspace(for: shop).selectedTab)
        #expect(!tab.canReadAgain)
        await tab.run()
        await tab.showNextPage()

        #expect(tab.canReadAgain)
        #expect(try await tab.document(at: 0).content.text.contains("1:0"))
        try await tab.export(to: URL(filePath: "/tmp/x.csv"))
        #expect(tab.notice == "Filas exportadas: 3")
        #expect(!tab.isRunning)
    }

    @Test func paletteRanksPrefixesBeforeScatteredLetters() {
        let items = ["pedidos_cliente", "Cerrar pestaña", "clientes"].map {
            PaletteItem(id: $0, title: $0, detail: "", symbol: "", action: {})
        }

        #expect(PaletteSearch.results(for: "cli", in: items).map(\.id) == ["clientes", "pedidos_cliente"])
        #expect(PaletteSearch.results(for: "pcl", in: items).map(\.id) == ["pedidos_cliente"])
        #expect(PaletteSearch.results(for: "", in: items).count == 3)
    }

    @Test func historyKeepsFavoritesAndSkipsCredentials() async {
        let library = ConnectionLibrary.fake(profiles: MemoryStore([shop]))
        let workspace = library.workspace(for: shop)
        let history = library.history

        workspace.didExecute("SELECT favorita", target: nil)
        history.toggleFavorite(history.entries[0].id)
        workspace.didExecute("SET PASSWORD = 'x'", target: nil)
        for number in 0..<(QueryHistory.limit + 5) {
            workspace.didExecute("SELECT \(number)", target: nil)
        }
        workspace.didExecute("SELECT favorita", target: nil)

        #expect(history.entries.count == QueryHistory.limit + 1)
        #expect(history.entries[0].isFavorite)
        #expect(history.entries(of: shop.id, matching: "PASSWORD", onlyFavorites: false).isEmpty)

        history.clear(connection: shop.id)
        #expect(history.entries.map(\.text) == ["SELECT favorita"])
    }
}
