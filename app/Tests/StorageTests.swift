import Foundation
import Testing
@testable import Comalli

struct StorageTests {
    @Test func profilesSurviveARoundTripWithoutAnyPasswordField() async throws {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let fileURL = folder.appending(path: "connections.json")
        let profile = ConnectionProfile(name: "Pedidos", project: "Tienda", username: "ana")

        try await JSONProfileStore(fileURL: fileURL).save([profile])
        let loaded = try await JSONProfileStore(fileURL: fileURL).load()
        let contents = try String(contentsOf: fileURL, encoding: .utf8)

        #expect(loaded == [profile])
        #expect(!contents.localizedCaseInsensitiveContains("password"))
    }

    @Test func missingFileMeansNoConnections() async throws {
        let fileURL = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).json")
        #expect(try await JSONProfileStore(fileURL: fileURL).load().isEmpty)
    }
}
