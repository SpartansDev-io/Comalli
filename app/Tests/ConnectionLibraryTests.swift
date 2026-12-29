import Foundation
import Testing
@testable import Comalli

@MainActor
struct ConnectionLibraryTests {
    private let credentials = MemoryCredentialStore()
    private let relay = IdleClosureRelay()
    private let shop = ConnectionProfile(name: "Pedidos", project: "Tienda")
    private let cache = ConnectionProfile(name: "Caché", project: "Tienda", engine: .redis)
    private let blog = ConnectionProfile(name: "Entradas", project: "Blog", engine: .mongodb)

    private func makeLibrary(
        store: MemoryProfileStore,
        failure: ConnectionError? = nil
    ) -> ConnectionLibrary {
        ConnectionLibrary(
            manager: FakeManager(failure: failure),
            idleClosures: relay.closedConnections,
            profileStore: store,
            credentialStore: credentials
        )
    }

    @Test func groupsProfilesByProjectInOrder() async {
        let library = makeLibrary(store: MemoryProfileStore([shop, cache, blog]))
        await library.load()

        #expect(library.groups().map(\.name) == ["Blog", "Tienda"])
        #expect(library.groups().last?.profiles.map(\.name) == ["Caché", "Pedidos"])
    }

    @Test func savesEditsAndDeletesAConnection() async throws {
        let store = MemoryProfileStore()
        let library = makeLibrary(store: store)
        await library.load()

        try await library.save(shop, password: "secreta")
        var renamed = shop
        renamed.name = "Ventas"
        try await library.save(renamed, password: "otra")
        #expect(await store.profiles == [renamed])
        #expect(try await library.password(for: shop.id) == "otra")

        await library.delete(shop.id)
        #expect(await store.profiles.isEmpty)
        #expect(await credentials.password(for: shop.id) == nil)
    }

    @Test func searchesByNameProjectHostOrEngine() async {
        let library = makeLibrary(store: MemoryProfileStore([shop, cache, blog]))
        await library.load()

        #expect(library.groups(matching: "tienda").flatMap(\.profiles).count == 2)
        #expect(library.groups(matching: "redis").flatMap(\.profiles) == [cache])
        #expect(library.groups(matching: "nada").isEmpty)
    }

    @Test func duplicatesAConnectionWithItsPassword() async throws {
        let library = makeLibrary(store: MemoryProfileStore())
        await library.load()
        try await library.save(shop, password: "secreta")

        await library.duplicate(shop)

        let copy = try #require(library.profiles.first { $0.id != shop.id })
        #expect(copy.name == "Pedidos (copia)")
        #expect(try await library.password(for: copy.id) == "secreta")
    }

    @Test func keepsSeveralConnectionsActiveAtOnce() async {
        let library = makeLibrary(store: MemoryProfileStore([shop, cache, blog]))
        await library.load()

        for profile in library.profiles {
            await library.connect(profile)
        }
        await library.disconnect(cache.id)

        #expect(library.status(of: shop.id) == .connected(FakeManager.info))
        #expect(library.status(of: blog.id) == .connected(FakeManager.info))
        #expect(library.status(of: cache.id) == .inactive)
    }

    @Test func showsTheReasonWhenConnectingFails() async {
        let library = makeLibrary(store: MemoryProfileStore([shop]), failure: .Timeout(seconds: 5))
        await library.connect(shop)

        let message = ConnectionError.Timeout(seconds: 5).localizedDescription
        #expect(library.status(of: shop.id) == .failed(message))
        #expect(message.contains("5 segundos"))
    }

    @Test func idleClosureReturnsTheConnectionToInactive() async throws {
        let library = makeLibrary(store: MemoryProfileStore([shop]))
        await library.connect(shop)
        let observer = Task { await library.observeIdleClosures() }

        relay.connectionClosedByInactivity(id: shop.id.uuidString)
        for _ in 0..<100 where library.status(of: shop.id) != .inactive {
            try await Task.sleep(for: .milliseconds(10))
        }
        observer.cancel()

        #expect(library.status(of: shop.id) == .inactive)
    }

    @Test func neverOverwritesAnUnreadableFile() async {
        let store = MemoryProfileStore([blog], loadFails: true)
        let library = makeLibrary(store: store)
        await library.load()

        await #expect(throws: ProfileStoreError.self) {
            try await library.save(shop, password: "")
        }
        #expect(library.errorMessage != nil)
        #expect(await store.profiles == [blog])
    }
}
