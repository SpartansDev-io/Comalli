import Foundation
import Testing
@testable import Comalli

struct KeychainStoreTests {
    @Test func createsUpdatesAndDeletesAPassword() async throws {
        let store = KeychainStore(service: "io.spartansdev.comalli.tests")
        let id = UUID()

        #expect(try await store.password(for: id) == nil)
        try await store.setPassword("primera", for: id)
        try await store.setPassword("segunda", for: id)
        #expect(try await store.password(for: id) == "segunda")
        try await store.setPassword(nil, for: id)
        #expect(try await store.password(for: id) == nil)
    }
}
