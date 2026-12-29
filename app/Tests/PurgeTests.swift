import Foundation
import Testing
@testable import Comalli

@MainActor
struct PurgeTests {
    private func library(
        manager: FakeManager,
        isReadOnly: Bool = false
    ) async -> (ConnectionLibrary, Workspace) {
        let profile = ConnectionProfile(name: "Caché", engine: .redis, database: "3", isReadOnly: isReadOnly)
        let library = ConnectionLibrary.fake(profiles: MemoryStore([profile]), manager: manager)
        await library.load()
        return (library, library.workspace(for: profile))
    }

    @Test func flushingReloadsWhatIsVisibleAndSaysHowMany() async throws {
        let manager = FakeManager(targets: ["sesion:*"])
        // El espacio de trabajo no retiene a su biblioteca.
        let (library, workspace) = await library(manager: manager)
        defer { withExtendedLifetime(library) {} }
        let tab = try #require(workspace.selectedTab)
        await workspace.loadTargets()
        await tab.run()
        await tab.showNextPage()

        try await workspace.purge(.database, id: "1")
        try await workspace.purge(.group(pattern: "sesion:*"), id: "2")

        #expect(workspace.redisDatabase == "3")
        #expect(workspace.keyGroups == ["sesion:*"])
        #expect(tab.pageNumber == 1)
        #expect(tab.notice == "Keys borradas: 42")
        let executed = await manager.server.executed
        #expect(executed.filter { $0.hasPrefix("PURGE") } == ["PURGE todo", "PURGE sesion:*"])
    }

    @Test func readOnlyConnectionsNeverPurge() async {
        let manager = FakeManager()
        let (library, workspace) = await library(manager: manager, isReadOnly: true)
        defer { withExtendedLifetime(library) {} }

        #expect(!workspace.allowsPurge)
        await #expect(throws: CellEditError.self) { try await workspace.purge(.database, id: "1") }
        #expect(await manager.server.executed.isEmpty)
    }

    @Test func aFailureWarnsThatSomeKeysMayBeGone() async {
        let manager = FakeManager(purgeFailure: .Timeout(seconds: 240))
        let (library, workspace) = await library(manager: manager)
        defer { withExtendedLifetime(library) {} }

        await #expect(throws: ConnectionFailure.self) {
            try await workspace.purge(.group(pattern: "sesion:*"), id: "1")
        }
    }
}
