import Foundation
import Testing
@testable import Comalli

@MainActor
struct QueryTabTests {
    private let shop = ConnectionProfile(name: "Pedidos")
    /// Las pestañas no retienen a la biblioteca.
    private let library: ConnectionLibrary
    private let tab: QueryTab

    init() throws {
        library = .fake(profiles: MemoryStore([shop]))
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
            failure: .Unreachable(detail: "sin red")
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
}
