import Foundation
import Testing
@testable import Comalli

@MainActor
struct QueryWorkspaceTests {
    private let shop = ConnectionProfile(name: "Pedidos")

    private func makeLibrary(failure: ConnectionError? = nil) -> ConnectionLibrary {
        ConnectionLibrary(
            manager: FakeManager(failure: failure),
            idleClosures: AsyncStream { $0.finish() },
            profileStore: MemoryProfileStore([shop]),
            credentialStore: MemoryCredentialStore()
        )
    }

    private func visibleCell(_ workspace: QueryWorkspace) -> String? {
        workspace.page?.rows.first?.first ?? nil
    }

    @Test func runningConnectsOnDemandAndPicksAUserDatabase() async {
        let library = makeLibrary()
        let workspace = library.workspace(for: shop)
        workspace.text = "SELECT 1"

        await workspace.run()

        #expect(library.status(of: shop.id).isConnected)
        #expect(visibleCell(workspace) == "tienda:SELECT 1:0")
    }

    @Test func pagesBelongToTheExecutedQueryNotToTheEditedText() async {
        let library = makeLibrary()
        let workspace = library.workspace(for: shop)
        workspace.text = "SELECT 1"
        await workspace.run()
        workspace.text = "SELECT 2"

        await workspace.showNextPage()
        await workspace.showNextPage()
        #expect(visibleCell(workspace) == "tienda:SELECT 1:2")
        #expect(!workspace.hasNextPage)

        await workspace.showPreviousPage()
        #expect(visibleCell(workspace) == "tienda:SELECT 1:1")
        #expect(workspace.pageNumber == 2)
    }

    @Test func failureKeepsTheReasonAndMarksTheConnection() async {
        let library = makeLibrary(failure: .Unreachable(detail: "sin red"))
        let workspace = library.workspace(for: shop)

        await workspace.run()

        #expect(workspace.errorMessage?.contains("sin red") == true)
        #expect(!library.status(of: shop.id).isConnected)
        #expect(!workspace.isRunning)
        #expect(workspace.page == nil && !workspace.hasPreviousPage)
    }
}
