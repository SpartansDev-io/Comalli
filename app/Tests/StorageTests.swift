import Foundation
import Testing
@testable import Comalli

struct StorageTests {
    @Test func profilesSurviveARoundTripWithoutAnyPasswordField() async throws {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let fileURL = folder.appending(path: "connections.json")
        let profile = ConnectionProfile(name: "Pedidos", project: "Tienda", username: "ana")

        try await JSONFileStore<[ConnectionProfile]>(fileURL: fileURL).save([profile])
        let loaded = try await JSONFileStore<[ConnectionProfile]>(fileURL: fileURL).load()
        let contents = try String(contentsOf: fileURL, encoding: .utf8)
        let attributes = try FileManager.default.attributesOfItem(atPath: fileURL.path)

        #expect(loaded == [profile])
        #expect(attributes[.posixPermissions] as? Int == 0o600)
        #expect(!contents.localizedCaseInsensitiveContains("password"))
    }

    @Test func readsFilesFromTheFirstVersion() throws {
        let json = #"""
        [{"id":"5E0B3C1E-7C0B-4B52-9A55-0B8C1F7D2A11","name":"Pedidos","project":"Tienda",
          "engine":"mysql","host":"localhost","port":3306,"username":"ana","database":"",
          "usesTLS":false}]
        """#
        let profiles = try JSONDecoder().decode([ConnectionProfile].self, from: Data(json.utf8))

        #expect(profiles.first?.name == "Pedidos")
        #expect(profiles.first?.isReadOnly == false)
        #expect(profiles.first?.ssh.isEnabled == false)
    }

    @Test func tunnelAndCertificateReachTheCoreOnlyWhenSet() {
        var profile = ConnectionProfile(name: "Pedidos")
        #expect(profile.coreConfig(password: nil).ssh == nil)
        #expect(profile.coreConfig(password: nil).caPath == nil)

        profile.ssh = SSHSettings(isEnabled: true, host: " bastion ")
        #expect(profile.coreConfig(password: nil).ssh?.host == "bastion")
        #expect(profile.coreConfig(password: nil).ssh?.username == nil)

        profile.ssh.host = " "
        #expect(!profile.isValid)
    }

    @Test func missingFileMeansNoConnections() async throws {
        let fileURL = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).json")
        #expect(try await JSONFileStore<[ConnectionProfile]>(fileURL: fileURL).load() == nil)
    }

    /// Los archivos que escribió cada versión publicada deben poder leerse
    /// siempre: perderlos sería perder las conexiones.
    @Test func readsFilesFromEveryPublishedVersion() async throws {
        let secondVersion = #"""
        [{"id":"5E0B3C1E-7C0B-4B52-9A55-0B8C1F7D2A11","name":"Pedidos","project":"Tienda",
          "engine":"mongodb","host":"localhost","port":27017,"username":"ana","database":"",
          "usesTLS":true,"isProduction":true,"isReadOnly":true}]
        """#
        let profiles = try JSONDecoder().decode(
            [ConnectionProfile].self,
            from: Data(secondVersion.utf8)
        )
        #expect(profiles.first?.isProduction == true)
        #expect(profiles.first?.caPath.isEmpty == true)

        let thirdVersionTabs = #"""
        {"5E0B3C1E-7C0B-4B52-9A55-0B8C1F7D2A11":{"selectedTabID":"0D2E7C54-3B0A-4C62-8D8E-0C2B7F1E9A01",
          "tabs":[{"id":"0D2E7C54-3B0A-4C62-8D8E-0C2B7F1E9A01","name":"","text":"SELECT 1","target":"t"}]}}
        """#
        let tabs = try JSONDecoder().decode(
            WorkspaceRegistry.Saved.self,
            from: Data(thirdVersionTabs.utf8)
        )
        #expect(tabs.values.first?.tabs.first?.text == "SELECT 1")
    }

    @MainActor
    @Test func importingAddsOnlyWhatIsMissing() async throws {
        let shop = ConnectionProfile(name: "Pedidos")
        var renamed = shop
        renamed.name = "Otro nombre"
        let sales = ConnectionProfile(name: "Ventas")
        let store = MemoryStore([shop])
        let library = ConnectionLibrary.fake(profiles: store)
        await library.load()

        let added = try await library.importProfiles([renamed, sales, sales])

        #expect(added == 1)
        #expect(await store.value?.map(\.name) == ["Pedidos", "Ventas"])
    }
}
