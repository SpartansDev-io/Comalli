import Foundation
import Testing
@testable import Comalli

@MainActor
struct UpdaterTests {
    private final class Quits {
        var count = 0
    }

    private let quits = Quits()

    private func updater(_ source: FakeReleases, version: String = "0.0.9") -> Updater {
        let app = InstalledApp(url: URL(filePath: "/tmp/Comalli.app"), version: version)
        return Updater(app: app, source: source) { [quits] in quits.count += 1 }
    }

    @Test func comparesVersionsByNumber() {
        #expect("0.0.10".isNewer(than: "0.0.9"))
        #expect(!"0.0.9".isNewer(than: "0.0.9"))
        #expect(!"0.0.2".isNewer(than: "0.3.0"))
    }

    @Test func offersANewerVersionWithoutInterrupting() async {
        let updater = updater(FakeReleases(latest: "0.0.10"))
        await updater.checkNow()
        #expect(updater.state == .available("0.0.10"))
        #expect(updater.message == nil)
    }

    @Test func saysWhenThereIsNothingNew() async {
        let updater = updater(FakeReleases(latest: "0.0.9"))
        await updater.checkNow()
        #expect(updater.state == .idle)
        #expect(updater.message?.contains("0.0.9") == true)
    }

    @Test func localBuildsDoNotUpdate() async {
        let updater = updater(FakeReleases(latest: "0.0.10", isPublished: false))
        await updater.checkNow()
        #expect(updater.state == .idle)
        #expect(updater.message != nil)
    }

    @Test func aFailedDownloadCanBeRetried() async {
        let updater = updater(FakeReleases(latest: "0.0.10", failure: .untrusted))
        await updater.checkNow()
        await updater.install()
        #expect(updater.state == .available("0.0.10"))
        #expect(updater.message != nil)
        #expect(quits.count == 0)
    }

    @Test func cancellingTheExitOffersTheUpdateAgain() async throws {
        let updater = updater(FakeReleases(latest: "0.0.10"))
        await updater.checkNow()
        await updater.install()
        #expect(updater.state == .installing)
        #expect(quits.count == 1)

        await updater.quitWasCancelled()
        #expect(updater.state == .available("0.0.10"))
        // Ya no hay nada preparado: salir después no reemplaza la app.
        try await updater.finishBeforeExit { [:] }
    }

    @Test func theNewVersionStoresTheReceivedPasswords() async throws {
        let id = UUID()
        let store = MemoryCredentialStore()
        let input = Pipe()
        try input.fileHandleForWriting.write(contentsOf: JSONEncoder().encode([id: "secreta"]))
        try input.fileHandleForWriting.close()
        await PasswordHandover.receive(from: input.fileHandleForReading, into: store)
        #expect(await store.password(for: id) == "secreta")
    }

    @Test func rejectsAnAppWithoutTheInstalledCertificate() {
        #expect(throws: UpdateError.self) {
            try InstalledApp.current.checkCanBeReplaced(by: Bundle.main.bundleURL)
        }
    }
}

private struct FakeReleases: ReleaseSource {
    let latest: String
    var isPublished = true
    var failure: UpdateError?

    func canUpdate() async -> Bool {
        isPublished
    }

    func latestVersion() async throws -> String {
        latest
    }

    func prepareUpdate() async throws -> URL {
        if let failure { throw failure }
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        return folder.appending(path: "Comalli.app")
    }
}
