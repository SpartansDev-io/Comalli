import Foundation
import Testing
@testable import Comalli

@MainActor
struct ProjectTests {
    private let shop = ConnectionProfile(name: "Pedidos", project: "Tienda")
    private let store = MemoryStore<[String]>()
    private let library: ConnectionLibrary

    init() async {
        library = .fake(profiles: MemoryStore([shop]), projects: store)
        await library.load()
    }

    @Test func anEmptyProjectIsShownAndRemembered() async throws {
        #expect(try await library.createProject(named: " Blog ") == "Blog")

        #expect(library.projects == ["Blog", "Tienda"])
        #expect(library.groups().map(\.name) == ["Blog", "Tienda"])
        #expect(library.groups(matching: "pedidos").map(\.name) == ["Tienda"])
        #expect(await store.value == ["Blog"])

        await library.removeEmptyProject("Blog")
        #expect(library.projects == ["Tienda"])
    }

    @Test func rejectsAlmostIdenticalNames() async {
        await #expect(throws: ProjectError.alreadyExists("Tienda")) {
            try await library.createProject(named: "tienda ")
        }
        await #expect(throws: ProjectError.emptyName) {
            try await library.createProject(named: " ")
        }
    }

    @Test func renamingMovesItsConnections() async throws {
        try await library.renameProject("Tienda", to: "TIENDA")

        #expect(library.projects == ["TIENDA"])
        #expect(library.profile(id: shop.id)?.project == "TIENDA")
    }
}
